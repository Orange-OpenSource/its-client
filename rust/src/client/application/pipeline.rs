/*
 * Software Name : libits-client
 * SPDX-FileCopyrightText: Copyright (c) Orange SA
 * SPDX-License-Identifier: MIT
 *
 * This software is distributed under the MIT license,
 * see the "LICENSE.txt" file for more details or https://opensource.org/license/MIT/
 *
 * Authors: see CONTRIBUTORS.md
 */

use crate::client::application::analyzer::Analyzer;
use crate::client::configuration::Configuration;
use crate::exchange::message::information::Information;
use crate::exchange::sequence_number::SequenceNumber;
use crate::transport::mqtt::mqtt_client::{MqttClient, listen};
use crate::transport::mqtt::mqtt_router;
use crate::transport::mqtt::mqtt_router::BoxedReception;
use crate::transport::mqtt::topic::Topic;
use crate::transport::packet::{Packet, ReceptionTime};
use crate::transport::payload::Payload;
use crossbeam_channel::{Receiver, Sender, unbounded};
use log::{debug, error, info, trace, warn};
use rumqttc::{Event, EventLoop};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::sync::{Arc, RwLock};
use std::thread;
use std::thread::JoinHandle;
use std::time::Duration;
use threadpool::ThreadPool;

/// This mod provides a specific `run` function that works with two MQTT brokers, one for
/// subscription and the other for publishing
///
/// See:
/// * [MqttConfiguration](crate::client::configuration::mqtt_configuration::MqttConfiguration)
pub mod dual_mqtt_pipeline;

/// Struct holding the result of the output exchanges filter thread initialization
///
/// Holding:
/// - one [exchange][1] channel receiver for exchange sending monitoring
/// - one [exchange][1]/cause channel receiver for exchange MQTT publishing
/// - the [join handle][2] to manage the tread's termination
///
/// [1]: Exchange
/// [2]: JoinHandle
type FilterPipes<T, P> = (Receiver<Packet<T, P>>, JoinHandle<()>);

/// Struct holding the result of the output exchanges router dispatch thread initialization
///
/// Holding:
/// - the [exchange][1] channel receiver to provide to the analysis threads
/// - the [exchange][1]/cause channel receiver to provide to the monitoring thread
/// - the [information][2] channel receiver to provide to configuration updater thread
/// - the [join handle][3] to manage the thread's termination
///
/// [1]: Exchange
/// [2]: Information
/// [3]: JoinHandle
type DispatchPipes<T, P> = (Receiver<Packet<T, P>>, JoinHandle<()>);

pub async fn run<A, C, InTopic, OutTopic, In, Out>(
    configuration: Arc<Configuration>,
    context: Arc<RwLock<C>>,
    sequence_number: Arc<RwLock<SequenceNumber>>,
    subscription_list: &[InTopic],
) where
    A: Analyzer<InTopic, OutTopic, In, Out, C>,
    InTopic: Topic + 'static,
    OutTopic: Topic + 'static,
    In: Payload + for<'i> Deserialize<'i> + Send + 'static,
    Out: Payload + Send + 'static,
    C: Send + Sync + 'static,
{
    let thread_count = configuration.mobility.thread_count;
    info!("Analysis thread count set to: {thread_count}");

    loop {
        let (mut mqtt_client, event_loop) = MqttClient::new(&configuration.mqtt);
        mqtt_client_subscribe(subscription_list, &mut mqtt_client).await;

        let (event_receiver, mqtt_client_listen_handle) = mqtt_client_listen_thread(event_loop);
        let (item_receiver, mqtt_router_dispatch_handle) =
            mqtt_router_dispatch_thread(subscription_list.to_vec(), event_receiver);

        let analysis_pool = threadpool::ThreadPool::with_name("Analysis".to_string(), thread_count);

        let (analyser_sender, analyser_receiver) = unbounded();
        run_analyzers::<A, C, InTopic, OutTopic, In, Out>(
            &analysis_pool,
            thread_count,
            &item_receiver,
            &analyser_sender,
            &configuration,
            &context,
            &sequence_number,
        );
        // Drop the original sender as only clones in threads remains
        drop(analyser_sender);

        let (publish_item_receiver, filter_handle) =
            filter_thread::<OutTopic, Out>(configuration.clone(), analyser_receiver);

        mqtt_client_publish(publish_item_receiver, &mut mqtt_client).await;

        debug!("Start mqtt_client_listen_handler joining...");
        mqtt_client_listen_handle.await.unwrap();
        debug!("Start mqtt_router_dispatch_handler joining...");
        mqtt_router_dispatch_handle.join().unwrap();
        debug!("Start analyser_generate_handler joining...");
        analysis_pool.join();
        debug!("Start filter_handle joining...");
        filter_handle.join().unwrap();

        warn!("Loop done");
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

fn run_analyzers<A, C, InTopic, OutTopic, In, Out>(
    thread_pool: &ThreadPool,
    thread_count: usize,
    item_receiver: &Receiver<Packet<InTopic, In>>,
    analyzer_sender: &Sender<Packet<OutTopic, Out>>,
    configuration: &Arc<Configuration>,
    context: &Arc<RwLock<C>>,
    sequence_number: &Arc<RwLock<SequenceNumber>>,
) where
    A: Analyzer<InTopic, OutTopic, In, Out, C>,
    InTopic: Topic + 'static,
    OutTopic: Topic + 'static,
    In: Payload + for<'i> Deserialize<'i> + Send + 'static,
    Out: Payload + Send + 'static,
    C: Send + Sync + 'static,
{
    for _ in 0..thread_count {
        let rx = item_receiver.clone();
        let tx = analyzer_sender.clone();
        let configuration_clone = configuration.clone();
        let context_clone = context.clone();
        let seq_num_clone = sequence_number.clone();
        thread_pool.execute(move || {
            info!("Starting analyser generation...");
            trace!("Analyser generation closure entering...");
            let mut analyser = A::new(configuration_clone, context_clone, seq_num_clone);
            loop {
                match rx.recv() {
                    Ok(item) => {
                        for publish_item in analyser.analyze(item.clone()) {
                            if let Err(error) = tx.send(publish_item) {
                                error!("Stopped to send analyser: {error}");
                                // break is not enough here as it only exits the for when we
                                // need to exit the loop it is in, so use return instead
                                return;
                            }
                        }
                        trace!("Analyser generation closure finished");
                    }
                    Err(recv_error) => {
                        info!("Exiting analysis thread: {recv_error}");
                        break;
                    }
                }
            }
        });
    }
}

/// Output packet filter thread
///
/// This thread filters the packets returned by the analyzer to check if they have to be sent or not
/// This was first in place due to RoR[^1] management
///
/// [^1]: Region of Responsibility
fn filter_thread<T, P>(
    _configuration: Arc<Configuration>,
    exchange_receiver: Receiver<Packet<T, P>>,
) -> FilterPipes<T, P>
where
    T: Topic + 'static,
    P: Payload + Send + 'static,
{
    info!("Starting filtering...");
    let (publish_sender, publish_receiver) = unbounded();
    let handle = thread::Builder::new()
        .name("filter".into())
        .spawn(move || {
            trace!("Filter closure entering...");
            loop {
                match exchange_receiver.recv() {
                    Ok(item) => {
                        // FIXME Topic does not hold geo_extension anymore
                        //assumed clone, we just send the GeoExtension
                        // if configuration.is_in_region_of_responsibility(item.topic.geo_extension.clone()) {
                        if let Err(error) = publish_sender.send(item) {
                            error!("Stopped to send publish: {error}");
                            return;
                        }
                        trace!("Filter closure finished");
                    }
                    Err(recv_error) => {
                        info!("Exiting filter thread: {recv_error}");
                        break;
                    }
                }
            }
        })
        .unwrap();
    info!("Filter started");
    (publish_receiver, handle)
}

fn mqtt_client_listen_thread(
    event_loop: EventLoop,
) -> (Receiver<Event>, tokio::task::JoinHandle<()>) {
    info!("Starting MQTT listening thread...");
    let (event_sender, event_receiver) = unbounded();
    let handle = tokio::task::spawn(async move {
        trace!("MQTT listening closure entering...");
        listen(event_loop, event_sender).await;
        trace!("MQTT listening closure finished");
    });
    info!("MQTT listening thread started");
    (event_receiver, handle)
}

async fn mqtt_client_subscribe<T: Topic>(topic_list: &[T], client: &mut MqttClient) {
    info!("MQTT client subscribing starting...");
    let topic_subscription_list: Vec<_> = topic_list
        .iter()
        .map(|t| {
            format!(
                "{}{}",
                t,
                // TODO challenge if we can switch to a standard GeoTopic (adding a uuid as last required part) to simplify the code
                if t.to_string().contains(Information::TYPE) {
                    "/#"
                } else {
                    "/+/#"
                }
            )
        })
        .collect();

    // NOTE: we share the topic list with the dispatcher
    client.subscribe(&topic_subscription_list).await;
    info!("MQTT client subscribing finished");
}

async fn mqtt_client_publish<T, P>(
    publish_item_receiver: Receiver<Packet<T, P>>,
    client: &mut MqttClient,
) where
    T: Topic,
    P: Payload,
{
    info!("Starting MQTT publishing thread...");

    loop {
        match publish_item_receiver.recv() {
            Ok(packet) => {
                debug!("Start packet publishing...");
                client.publish(packet).await;
                debug!("Packet published");
            }
            Err(recv_err) => {
                info!("Exiting MQTT publish thread: {recv_err}");
                break;
            }
        }
    }
    info!("MQTT publishing thread stopped");
}

/// Incoming packets dispatching thread
fn mqtt_router_dispatch_thread<T, P>(
    topic_list: Vec<T>,
    event_receiver: Receiver<Event>,
) -> DispatchPipes<T, P>
where
    T: Topic + 'static,
    P: Payload + for<'p> Deserialize<'p> + Send + 'static,
{
    info!("Starting mqtt router dispatching...");
    let (exchange_sender, exchange_receiver) = unbounded();

    let handle = thread::Builder::new()
        .name("mqtt-router-dispatcher".into())
        .spawn(move || {
            trace!("MQTT router dispatching closure entering...");
            let router = &mut mqtt_router::MqttRouter::default();

            for topic in topic_list.iter() {
                router.add_route(topic.clone(), deserialize::<P>)
            }

            loop {
                match event_receiver.recv() {
                    Ok(event) => {
                        let received_at = ReceptionTime::now();
                        match router.handle_event(event) {
                            Some((topic, (reception, properties))) => {
                                trace!("Topic: {topic}");
                                if let Ok(value) = reception.downcast::<P>() {
                                    let item = Packet {
                                        topic,
                                        payload: *value,
                                        properties,
                                        received_at: Some(received_at),
                                    };
                                    match exchange_sender.send(item.clone()) {
                                        Ok(()) => trace!("MQTT exchange sent"),
                                        Err(error) => {
                                            error!("Stopped to send mqtt exchange: {error}");
                                            return;
                                        }
                                    }
                                }
                            }
                            None => trace!("No mqtt response to send"),
                        }
                    }
                    Err(recv_err) => {
                        info!("Exiting MQTT routing thread: {recv_err}");
                        break;
                    }
                }
            }
            trace!("MQTT router dispatching closure finished");
        })
        .unwrap();
    info!("MQTT router dispatching started");
    (exchange_receiver, handle)
}

fn deserialize<T>(publish: rumqttc::Publish) -> Option<BoxedReception>
where
    T: DeserializeOwned + Payload + 'static + Send,
{
    // Incoming publish from the broker
    match String::from_utf8(publish.payload.to_vec()) {
        Ok(message) => {
            let message_str = message.as_str();
            match serde_json::from_str::<T>(message_str) {
                Ok(message) => {
                    trace!("Message parsed");
                    return Some((Box::new(message), publish.properties.unwrap_or_default()));
                }
                Err(e) => warn!("Parse error({e}) on: {message_str}"),
            }
        }
        Err(e) => warn!("Format error: {e}"),
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exchange::Exchange;
    use crate::exchange::message::Message;
    use crate::exchange::message::binary_message::BinaryMessage;
    use rumqttc::{Incoming, Publish};
    use std::convert::Infallible;
    use std::fmt;
    use std::str::FromStr;
    use std::time::Instant;

    #[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
    struct TimedTopic {
        route: String,
        parsed_at: Option<Instant>,
    }

    impl FromStr for TimedTopic {
        type Err = Infallible;

        fn from_str(value: &str) -> Result<Self, Self::Err> {
            Ok(Self {
                route: value.into(),
                parsed_at: Some(Instant::now()),
            })
        }
    }

    impl fmt::Display for TimedTopic {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(&self.route)
        }
    }

    impl Topic for TimedTopic {
        fn as_route(&self) -> String {
            self.route.clone()
        }
    }

    fn incoming(topic: &str, payload: impl serde::Serialize) -> Event {
        Event::Incoming(Incoming::Publish(Publish {
            topic: topic.as_bytes().to_vec().into(),
            payload: serde_json::to_vec(&payload).unwrap().into(),
            ..Default::default()
        }))
    }

    #[test]
    fn mqtt_dispatch_dates_packets_before_parsing_and_preserves_receipt_across_queues() {
        let (sender, receiver) = unbounded();
        let (exchanges, handle) = mqtt_router_dispatch_thread::<TimedTopic, Exchange>(
            vec![
                TimedTopic::from_str("test/exchange").unwrap(),
                TimedTopic::from_str("test/info").unwrap(),
            ],
            receiver,
        );
        let exchange = Exchange::new(
            "sender".into(),
            1,
            "1".into(),
            Vec::new(),
            None,
            Message::BM(BinaryMessage {
                version: "1".into(),
                payload: "AA==".into(),
            }),
        );
        let before = crate::now();
        sender.send(incoming("test/exchange", &exchange)).unwrap();
        sender
            .send(incoming("test/info", Information::default()))
            .unwrap();
        drop(sender);
        handle.join().unwrap();

        let exchange_packet = exchanges.recv().unwrap();
        let after = crate::now();
        assert_eq!(
            exchange_packet.payload.timestamp, 1,
            "Sender dates must remain unchanged"
        );
        let receipt = exchange_packet
            .received_at
            .expect("MQTT packets must carry local reception clocks");
        assert!((before..=after).contains(&receipt.wall));
        assert!(receipt.monotonic <= exchange_packet.topic.parsed_at.unwrap());
        let outgoing = Packet::new(exchange_packet.topic, exchange_packet.payload);
        assert!(
            outgoing.received_at.is_none(),
            "A new publication must not inherit input ingress"
        );
    }
}

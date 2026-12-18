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
use crate::client::application::pipeline::deserialize;
use crate::client::application::pipeline::mqtt_client_listen_thread;
use crate::client::application::pipeline::mqtt_client_subscribe;
use crate::client::configuration::Configuration;
use crate::exchange::sequence_number::SequenceNumber;
use crate::transport::mqtt::mqtt_client::MqttClient;
use crate::transport::mqtt::mqtt_router;
use crate::transport::mqtt::topic::Topic;
use crate::transport::packet::Packet;
use crate::transport::payload::Payload;
use crossbeam_channel::{Receiver, unbounded};
use log::{debug, error, info, trace, warn};
use rumqttc::{Event, EventLoop};
use serde::Deserialize;
use std::sync::{Arc, RwLock};
use std::thread;
use std::thread::JoinHandle;
use std::time::Duration;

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
        let (mut subscription_mqtt_client, event_loop) = MqttClient::new(&configuration.mqtt);
        mqtt_client_subscribe(subscription_list, &mut subscription_mqtt_client).await;

        let (event_receiver, mqtt_client_listen_handle) = mqtt_client_listen_thread(event_loop);
        let (item_receiver, mqtt_router_dispatch_handle) =
            mqtt_router_dispatch_thread(subscription_list.to_vec(), event_receiver);

        let analysis_pool = threadpool::ThreadPool::with_name("Analysis".to_string(), thread_count);

        let (analyser_sender, analyser_receiver) = unbounded();
        for _ in 0..thread_count {
            let rx = item_receiver.clone();
            let tx = analyser_sender.clone();
            let configuration_clone = configuration.clone();
            let context_clone = context.clone();
            let seq_num_clone = sequence_number.clone();
            analysis_pool.execute(move || {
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
        // Drop the original sender as only clones in threads remains
        drop(analyser_sender);

        let (publish_item_receiver, filter_handle) =
            filter_thread::<OutTopic, Out>(configuration.clone(), analyser_receiver);

        let _client_handle: Option<MqttClient> =
            if let Some(pub_mqtt_configuration) = &configuration.mqtt.publish_options {
                let (client, event_loop_out) = MqttClient::new(&pub_mqtt_configuration);
                mqtt_client_publish(publish_item_receiver, &client, Some(event_loop_out)).await;
                Some(client)
            } else {
                mqtt_client_publish(publish_item_receiver, &subscription_mqtt_client, None).await;
                None
            };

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

async fn mqtt_client_publish<T, P>(
    publish_item_receiver: Receiver<Packet<T, P>>,
    mqtt_client: &MqttClient,
    pub_event_loop: Option<EventLoop>,
) where
    T: Topic,
    P: Payload,
{
    info!("Starting MQTT publishing thread...");

    if let Some(mut pub_event_loop) = pub_event_loop {
        info!("Starting MQTT publishing event loop...");
        tokio::spawn(async move {
            info!("Publish event loop started");
            let mut retry_delay = tokio::time::Duration::from_millis(1_000);
            let max_retry_delay = tokio::time::Duration::from_millis(60_000);

            loop {
                match pub_event_loop.poll().await {
                    Ok(event) => {
                        debug!("Publish event: {event:?}");
                        // Reset retry delay on successful event
                        retry_delay = tokio::time::Duration::from_millis(1_000);
                    }
                    Err(e) => {
                        error!("Publish event loop error: {e:?}");
                        info!("Retrying publish connection in {:?}", retry_delay);
                        tokio::time::sleep(retry_delay).await;

                        // Exponential backoff
                        retry_delay = std::cmp::min(retry_delay * 2, max_retry_delay);
                    }
                }
            }
        });
    }

    loop {
        match publish_item_receiver.recv() {
            Ok(packet) => {
                debug!("Start packet publishing...");
                debug!("Topic: {}", packet.topic);
                debug!("Packet payload: {:?}", packet.payload);
                mqtt_client.publish(packet).await;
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
                    Ok(event) => match router.handle_event(event) {
                        Some((topic, (reception, properties))) => {
                            trace!("Topic: {topic}");
                            if let Ok(value) = reception.downcast::<P>() {
                                let item = Packet {
                                    topic,
                                    payload: *value,
                                    properties,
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
                    },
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

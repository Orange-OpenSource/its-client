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
use crate::client::application::pipeline::mqtt_client_subscribe;
use crate::client::application::pipeline::{filter_thread, mqtt_router_dispatch_thread};
use crate::client::application::pipeline::{mqtt_client_listen_thread, run_analyzers};
use crate::client::configuration::Configuration;
use crate::exchange::sequence_number::SequenceNumber;
use crate::transport::mqtt::mqtt_client::MqttClient;
use crate::transport::mqtt::topic::Topic;
use crate::transport::packet::Packet;
use crate::transport::payload::Payload;
use crossbeam_channel::{Receiver, unbounded};
use log::{debug, error, info, warn};
use rumqttc::EventLoop;
use serde::Deserialize;
use std::sync::{Arc, RwLock};
use std::time::Duration;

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

        let _client_handle: MqttClient =
            if let Some(pub_mqtt_configuration) = &configuration.mqtt.publish_options {
                let (client, event_loop_out) = MqttClient::new(&pub_mqtt_configuration);
                mqtt_client_publish(publish_item_receiver, &client, Some(event_loop_out)).await;
                client
            } else {
                panic!("Missing [mqtt.publish] in configuration");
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

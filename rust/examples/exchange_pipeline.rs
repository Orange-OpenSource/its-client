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
// This example's main function  does not compile when telemetry feature is enabled.
// A dedicated main is then used to tell so but it makes all imports unused
// Disable unused imports warnings if telemetry feature is enabled
#![cfg_attr(feature = "telemetry", allow(unused))]

use std::fmt::{Display, Formatter};
use std::path::Path;
use std::sync::{Arc, RwLock};

use clap::{Arg, Command};
use ini::Ini;
use libits::client::application::analyzer::Analyzer;
use libits::client::application::pipeline::payload_pipeline;
use libits::client::configuration::Configuration;
use libits::client::logger::create_stdout_logger;
use libits::exchange::sequence_number::SequenceNumber;
use libits::transport::mqtt::mqtt_client::MqttClient;
use libits::transport::mqtt::geo_topic::GeoTopic;
use libits::transport::packet::Packet;
use log::{error, info};
use rumqttc::Event;
use serde_json::Value;
use std::str::FromStr;
use std::thread;
use std::time::Duration;
use libits::exchange::{Exchange, PathElement};
use libits::exchange::etsi::cooperative_awareness_message::CooperativeAwarenessMessage;
use libits::exchange::message::Message;
use libits::now;
use libits::transport::mqtt::geo_topic::message_type::MessageType::CAM;
use libits::transport::payload;

#[derive(Default)]
struct Counter {
    json: u128,
}

struct ExchangeAnalyzerExample {
    context: Arc<RwLock<Counter>>,
}

impl Analyzer<GeoTopic, GeoTopic, Value, Value, Counter> for ExchangeAnalyzerExample {
    fn new(
        _configuration: Arc<Configuration>,
        context: Arc<RwLock<Counter>>,
        _sequence_number: Arc<RwLock<SequenceNumber>>,
    ) -> Self {
        Self { context }
    }

    fn analyze(
        &mut self,
        packet: Packet<GeoTopic, Value>,
    ) -> Vec<Packet<GeoTopic, Value>> {
        let count = {
            let mut count = self.context.write().unwrap();
            count.json += 1;
            count.json
        };

        info!("JSON packet #{} received: {}", count, packet.payload);

        Vec::new()
    }
}

#[cfg(feature = "telemetry")]
fn main() {
    eprintln!("json_pipeline_counter is not supported with the telemetry feature");
}

#[cfg(not(feature = "telemetry"))]
#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let matches = Command::new("ITS JSON pipeline counter client")
        .version("0.1.0")
        .about("MQTT example counting messages that contain JSON payload using the JSON pipeline")
        .arg(
            Arg::new("config-file-path")
                .short('c')
                .long("config")
                .default_value("examples/config.ini")
                .value_name("CONFIG_FILE_PATH")
                .help("Path to the configuration file"),
        )
        .get_matches();

    let _logger = create_stdout_logger().expect("Logger initialization failed");

    let mut configuration = Configuration::try_from(
        Ini::load_from_file(Path::new(
            matches.get_one::<String>("config-file-path").unwrap(),
        ))
            .expect("Failed to load config file as Ini"),
    )
        .expect("Failed to create Configuration from loaded Ini");
    configuration
        .mqtt
        .mqtt_options
        .set_max_packet_size(Some(256_000));

    let topics = vec![GeoTopic::from_str("default/outQueue/v2x/cam").expect("Failed to parse topic")];

    let mut send_configuration = configuration.clone();
    tokio::spawn(async move {
        send_configuration
            .mqtt
            .mqtt_options
            .set_client_id(format!("libits-example-{:?}", thread::current().id()));
        let (client, mut event_loop) = MqttClient::new(&send_configuration.mqtt.mqtt_options);
        loop {
            client
                .publish(Packet::new(
                    GeoTopic::from_str("default/outQueue/v2x/cam/notreal/0/1/2/3")
                        .expect("Failed to parse string as GeoTopic"),
                    *Exchange::new(
                        "notreal".to_string(),
                        now(),
                        "1.0.0".to_string(),
                        Vec::new(),
                        None,
                        Message::CAM(CooperativeAwarenessMessage::default()),
                    )))
                .await;
            loop {
                match event_loop.poll().await {
                    Ok(Event::Outgoing(_)) => {
                        break;
                    }
                    Err(e) => {
                        error!("Connection error received: {e:?}");
                        info!("Exiting...");
                        break;
                    }
                    _ => (),
                }
                thread::sleep(Duration::from_millis(500));
            }
        }
    });

    payload_pipeline::run::<ExchangeAnalyzerExample, Counter, GeoTopic, GeoTopic, Value, Value>(
        Arc::new(configuration),
        Arc::new(RwLock::new(Counter::default())),
        Arc::new(RwLock::new(SequenceNumber::new(u16::MAX.into()))),
        &topics,
    )
        .await;

    info!("JSON pipeline counter example exited");
}

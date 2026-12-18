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
#[cfg(feature = "telemetry")]
use opentelemetry::propagation::{Extractor, Injector};

use rumqttc::PublishProperties;
use std::fmt::Debug;
use std::time::Instant;

use crate::transport::mqtt::topic::Topic;
use crate::transport::payload::Payload;

/// Local MQTT ingress clocks, independent of payload dates and never sent on the wire.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReceptionTime {
    /// Unix (UTC) milliseconds at reception, comparable with payload timestamps.
    pub wall: u64,
    /// Monotonic clock at reception, only meaningful to measure internal latencies.
    pub monotonic: Instant,
}

impl ReceptionTime {
    pub fn now() -> Self {
        Self {
            wall: crate::now(),
            monotonic: Instant::now(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Packet<T, P>
where
    T: Topic,
    P: Payload,
{
    pub topic: T,
    pub payload: P,
    pub properties: PublishProperties,
    pub received_at: Option<ReceptionTime>,
}

impl<T: Topic, P: Payload> Packet<T, P> {
    pub fn new(topic: T, payload: P) -> Self {
        Self {
            topic,
            payload,
            properties: PublishProperties::default(),
            received_at: None,
        }
    }
}

#[cfg(feature = "telemetry")]
impl<T: Topic, P: Payload> Injector for Packet<T, P> {
    fn set(&mut self, key: &str, value: String) {
        self.properties
            .user_properties
            .push((key.to_string(), value));
    }
}

#[cfg(feature = "telemetry")]
impl<T: Topic, P: Payload> Extractor for Packet<T, P> {
    fn get(&self, key: &str) -> Option<&str> {
        self.properties
            .user_properties
            .iter()
            .find(|(k, _)| key == k)
            .map(|(_, value)| value.as_str())
    }

    fn keys(&self) -> Vec<&str> {
        self.properties
            .user_properties
            .iter()
            .map(|(key, _)| key.as_str())
            .collect::<Vec<&str>>()
    }
}

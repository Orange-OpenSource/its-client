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

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Maximum representable `TimestampIts` value (2^42 - 1)
const MAX_ETSI_TIMESTAMP: u64 = 4_398_046_511_103;

fn validate_etsi_timestamp(value: u64) -> Result<(), String> {
    if value > MAX_ETSI_TIMESTAMP {
        return Err(format!(
            "TimestampIts out of range [0, {MAX_ETSI_TIMESTAMP}] (actual={value})"
        ));
    }
    Ok(())
}

pub(super) fn serialize_etsi_timestamp<S: Serializer>(
    value: &u64,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    validate_etsi_timestamp(*value).map_err(serde::ser::Error::custom)?;
    value.serialize(serializer)
}

pub(super) fn deserialize_etsi_timestamp<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<u64, D::Error> {
    let value = u64::deserialize(deserializer)?;
    validate_etsi_timestamp(value).map_err(serde::de::Error::custom)?;
    Ok(value)
}

/// Maximum DENM `ValidityDuration` value (ETSI TS 102 637-2, one day)
const MAX_DENM_VALIDITY_DURATION: u32 = 86_400;

fn validate_denm_validity_duration(value: u32) -> Result<(), String> {
    if value > MAX_DENM_VALIDITY_DURATION {
        return Err(format!(
            "validityDuration out of range [0, {MAX_DENM_VALIDITY_DURATION}] (actual={value})"
        ));
    }
    Ok(())
}

pub(super) fn serialize_denm_validity_duration<S: Serializer>(
    value: &Option<u32>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    if let Some(seconds) = value {
        validate_denm_validity_duration(*seconds).map_err(serde::ser::Error::custom)?;
    }
    value.serialize(serializer)
}

pub(super) fn deserialize_denm_validity_duration<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u32>, D::Error> {
    let value = Option::<u32>::deserialize(deserializer)?;
    if let Some(seconds) = value {
        validate_denm_validity_duration(seconds).map_err(serde::de::Error::custom)?;
    }
    Ok(value)
}

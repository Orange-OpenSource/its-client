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

pub(super) trait ConfidenceValue {
    fn confidence_value(&self) -> Option<u16>;
}

impl ConfidenceValue for u8 {
    fn confidence_value(&self) -> Option<u16> {
        Some(u16::from(*self))
    }
}

impl ConfidenceValue for u16 {
    fn confidence_value(&self) -> Option<u16> {
        Some(*self)
    }
}

impl<T: ConfidenceValue> ConfidenceValue for Option<T> {
    fn confidence_value(&self) -> Option<u16> {
        self.as_ref().and_then(ConfidenceValue::confidence_value)
    }
}

fn validate(value: &impl ConfidenceValue, minimum: u16, maximum: u16) -> Result<(), String> {
    if let Some(value) = value.confidence_value()
        && !(minimum..=maximum).contains(&value)
    {
        return Err(format!(
            "confidence out of range [{minimum}, {maximum}] (actual={value})"
        ));
    }
    Ok(())
}

pub(super) fn serialize<
    T: Serialize + ConfidenceValue,
    S: Serializer,
    const MIN: u16,
    const MAX: u16,
>(
    value: &T,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    validate(value, MIN, MAX).map_err(serde::ser::Error::custom)?;
    value.serialize(serializer)
}

pub(super) fn deserialize<
    'de,
    T: Deserialize<'de> + ConfidenceValue,
    D: Deserializer<'de>,
    const MIN: u16,
    const MAX: u16,
>(
    deserializer: D,
) -> Result<T, D::Error> {
    let value = T::deserialize(deserializer)?;
    validate(&value, MIN, MAX).map_err(serde::de::Error::custom)?;
    Ok(value)
}

pub(super) fn serialize_value<S: Serializer, const MAX: u16>(
    value: &u16,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    validate(value, 0, MAX).map_err(serde::ser::Error::custom)?;
    value.serialize(serializer)
}

pub(super) fn deserialize_value<'de, D: Deserializer<'de>, const MAX: u16>(
    deserializer: D,
) -> Result<u16, D::Error> {
    let value = u16::deserialize(deserializer)?;
    validate(&value, 0, MAX).map_err(serde::de::Error::custom)?;
    Ok(value)
}

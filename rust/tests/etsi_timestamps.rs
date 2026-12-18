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

//! Schema conformance integration tests for the ETSI date fields.
//!
//! These tests exercise the library only through its public serde traits on the
//! ETSI message structs, checking that `TimestampIts` dates and the DENM
//! `validityDuration` are accepted, rejected and round-tripped exactly within
//! the bounds declared by the supported JSON schemas. Messages whose only date
//! is a relative delta (`generationDeltaTime`) are bounded by their integer
//! type and are covered as a regression control here.

#![cfg(feature = "mobility")]

use libits::exchange::etsi::collective_perception_message::CollectivePerceptionMessage;
use libits::exchange::etsi::decentralized_environmental_notification_message::DecentralizedEnvironmentalNotificationMessage;

/// Maximum `TimestampIts` value declared by the supported JSON schemas (2^42 - 1)
const MAX_ETSI_TIMESTAMP: u64 = 4_398_046_511_103;
/// Maximum DENM `validityDuration` declared by the supported JSON schemas (one day)
const MAX_DENM_VALIDITY_DURATION: u32 = 86_400;

fn denm_with(bound_dates: bool, validity: &str) -> String {
    let (detection, reference) = if bound_dates {
        (
            MAX_ETSI_TIMESTAMP.to_string(),
            MAX_ETSI_TIMESTAMP.to_string(),
        )
    } else {
        (
            (MAX_ETSI_TIMESTAMP + 1).to_string(),
            (MAX_ETSI_TIMESTAMP + 1).to_string(),
        )
    };
    format!(
        r#"{{
            "protocol_version": 2,
            "station_id": 42,
            "management": {{
                "action_id": {{ "originating_station_id": 42, "sequence_number": 1 }},
                "detection_time": {detection},
                "reference_time": {reference},
                "event_position": {{
                    "latitude": 480000000,
                    "longitude": 70000000,
                    "altitude": {{ "value": 100, "confidence": 15 }},
                    "position_confidence_ellipse": {{
                        "semi_major": 4095, "semi_minor": 0, "semi_major_orientation": 3601
                    }}
                }},
                "station_type": 15,
                "validity_duration": {validity}
            }}
        }}"#
    )
}

fn cpm_with(reference_time: u64) -> String {
    format!(
        r#"{{
            "protocol_version": 2,
            "station_id": 42,
            "management_container": {{
                "reference_time": {reference_time},
                "reference_position": {{
                    "latitude": 480000000,
                    "longitude": 70000000,
                    "altitude": {{ "value": 100, "confidence": 15 }},
                    "position_confidence_ellipse": {{
                        "semi_major": 4095, "semi_minor": 0, "semi_major_orientation": 3601
                    }}
                }}
            }}
        }}"#
    )
}

#[test]
fn denm_accepts_dates_at_the_timestamp_its_bound() {
    let denm = serde_json::from_str::<DecentralizedEnvironmentalNotificationMessage>(&denm_with(
        true, "86400",
    ))
    .unwrap();
    assert_eq!(denm.management.detection_time, MAX_ETSI_TIMESTAMP);
    assert_eq!(denm.management.reference_time, MAX_ETSI_TIMESTAMP);
    assert_eq!(
        denm.management.validity_duration,
        Some(MAX_DENM_VALIDITY_DURATION)
    );
    assert!(serde_json::to_string(&denm).is_ok());
}

#[test]
fn denm_rejects_dates_above_the_timestamp_its_bound() {
    assert!(
        serde_json::from_str::<DecentralizedEnvironmentalNotificationMessage>(&denm_with(
            false, "600"
        ))
        .is_err()
    );

    let mut denm = serde_json::from_str::<DecentralizedEnvironmentalNotificationMessage>(
        &denm_with(true, "600"),
    )
    .unwrap();
    denm.management.detection_time = MAX_ETSI_TIMESTAMP + 1;
    assert!(serde_json::to_string(&denm).is_err());
}

#[test]
fn denm_rejects_validity_duration_above_one_day() {
    let validity = (MAX_DENM_VALIDITY_DURATION + 1).to_string();
    assert!(
        serde_json::from_str::<DecentralizedEnvironmentalNotificationMessage>(&denm_with(
            true, &validity
        ))
        .is_err()
    );

    let mut denm = serde_json::from_str::<DecentralizedEnvironmentalNotificationMessage>(
        &denm_with(true, "600"),
    )
    .unwrap();
    denm.management.validity_duration = Some(MAX_DENM_VALIDITY_DURATION + 1);
    assert!(serde_json::to_string(&denm).is_err());
}

#[test]
fn cpm_accepts_and_rejects_reference_time_at_the_timestamp_its_bound() {
    let cpm =
        serde_json::from_str::<CollectivePerceptionMessage>(&cpm_with(MAX_ETSI_TIMESTAMP)).unwrap();
    assert_eq!(cpm.management_container.reference_time, MAX_ETSI_TIMESTAMP);
    assert!(serde_json::to_string(&cpm).is_ok());

    assert!(
        serde_json::from_str::<CollectivePerceptionMessage>(&cpm_with(MAX_ETSI_TIMESTAMP + 1))
            .is_err()
    );

    let mut cpm =
        serde_json::from_str::<CollectivePerceptionMessage>(&cpm_with(MAX_ETSI_TIMESTAMP)).unwrap();
    cpm.management_container.reference_time = MAX_ETSI_TIMESTAMP + 1;
    assert!(serde_json::to_string(&cpm).is_err());
}

#[test]
fn cam_generation_delta_time_stays_bounded_by_its_type() {
    use libits::exchange::etsi::cooperative_awareness_message::CooperativeAwarenessMessage;
    use libits::mobility::position::Position;

    let mut cam = CooperativeAwarenessMessage::new(42, 5, Position::default(), 3.0, 0.1);
    cam.generation_delta_time = 65535;
    let json = serde_json::to_string(&cam).unwrap();
    let cam = serde_json::from_str::<CooperativeAwarenessMessage>(&json).unwrap();
    assert_eq!(cam.generation_delta_time, 65535);

    // Out of the u16 range, serde itself rejects the value.
    let broken = json.replace(
        "\"generation_delta_time\":65535",
        "\"generation_delta_time\":65536",
    );
    assert!(serde_json::from_str::<CooperativeAwarenessMessage>(&broken).is_err());
}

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

//! Schema conformance integration tests for the ETSI confidence fields.
//!
//! These tests exercise the library only through its public serde traits on the
//! ETSI message structs, checking that values are accepted, rejected and
//! round-tripped exactly within the bounds declared by the supported JSON schemas.

#![cfg(feature = "mobility")]

use libits::client::configuration::Configuration;
use libits::exchange::Exchange;
use libits::exchange::etsi::acceleration::{Acceleration, AccelerationMagnitude};
use libits::exchange::etsi::angle::Angle;
use libits::exchange::etsi::collective_perception_message::{PerceptionRegion, SensorInformation};
use libits::exchange::etsi::cooperative_awareness_message::CooperativeAwarenessMessage;
use libits::exchange::etsi::cooperative_awareness_message_113::HighFrequencyConfidence;
use libits::exchange::etsi::coordinate::CartesianCoordinate;
use libits::exchange::etsi::curvature::Curvature;
use libits::exchange::etsi::decentralized_environmental_notification_message::{
    AltitudeValue, DecentralizedEnvironmentalNotificationMessage, EventPoint, SituationContainer,
};
use libits::exchange::etsi::heading::Heading;
use libits::exchange::etsi::longitudinal_lane_position::LongitudinalLanePosition;
use libits::exchange::etsi::object_dimension::ObjectDimension;
use libits::exchange::etsi::perceived_object::{
    CartesianAngularVelocityComponent, ObjectClass, ObjectClassification, PerceivedObject,
};
use libits::exchange::etsi::reference_position::{Altitude, PositionConfidenceEllipse};
use libits::exchange::etsi::reference_position113::{
    PositionConfidence, PositionConfidenceEllipse as LegacyEllipse,
};
use libits::exchange::etsi::speed::Speed;
use libits::exchange::etsi::steering_wheel_angle::SteeringWheelAngle;
use libits::exchange::etsi::vehicle_length::VehicleLength;
use libits::exchange::etsi::velocity::Velocity;
use libits::exchange::etsi::yaw_rate::YawRate;
use libits::exchange::message::Message;
use libits::exchange::sequence_number::SequenceNumber;
use libits::mobility::mobile::Mobile;
use libits::mobility::position::Position;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const CAM_SCHEMAS: [&str; 3] = [
    include_str!("../../schema/cam/cam_schema_2-2-0.json"),
    include_str!("../../schema/cam/cam_schema_2-3-0.json"),
    include_str!("../../schema/cam/cam_schema_2-4-0.json"),
];
const DENM_SCHEMAS: [&str; 2] = [
    include_str!("../../schema/denm/denm_schema_2-2-0.json"),
    include_str!("../../schema/denm/denm_schema_2-3-0.json"),
];
const CPM_SCHEMAS: [&str; 2] = [
    include_str!("../../schema/cpm/cpm_schema_2-1-0.json"),
    include_str!("../../schema/cpm/cpm_schema_2-1-1.json"),
];

/// Checks that `field` of `fixture` deserializes, serializes and round-trips exactly
/// the numeric bounds declared by `bounds` in the schema, and rejects wrong types.
fn check_field<T: Serialize + DeserializeOwned>(fixture: T, field: &str, bounds: &Value) {
    let minimum = bounds["minimum"].as_u64().expect("schema minimum");
    let maximum = bounds["maximum"].as_u64().expect("schema maximum");
    let fixture = serde_json::to_value(fixture).unwrap();
    assert_eq!(
        fixture[field],
        bounds.get("default").cloned().unwrap_or(json!(maximum))
    );
    for value in [
        0,
        minimum.saturating_sub(1),
        minimum,
        maximum,
        maximum + 1,
        255,
        256,
        4095,
        4096,
        65535,
    ] {
        let mut candidate = fixture.clone();
        candidate[field] = json!(value);
        let decoded = serde_json::from_value::<T>(candidate);
        assert_eq!(
            decoded.is_ok(),
            (minimum..=maximum).contains(&value),
            "{field}={value}, bounds={bounds}"
        );
        if let Ok(decoded) = decoded {
            assert_eq!(serde_json::to_value(decoded).unwrap()[field], json!(value));
        }
    }
    for value in [json!(-1), json!(1.5), json!("1")] {
        let mut candidate = fixture.clone();
        candidate[field] = value;
        assert!(serde_json::from_value::<T>(candidate).is_err());
    }
}

/// Checks a `confidence` field: in-range values go through [`check_field`], and the
/// out-of-range instance built in Rust (not through deserialization) is rejected at
/// serialization time.
fn check_scalar_confidence<T: Serialize + DeserializeOwned>(
    valid: T,
    out_of_range: T,
    bounds: &Value,
) {
    check_field(valid, "confidence", bounds);
    assert!(serde_json::to_value(out_of_range).is_err());
}

/// Confidence bounds of the `$defs` entry named `definition`.
fn confidence_bounds<'a>(schema: &'a Value, definition: &str) -> &'a Value {
    &schema["$defs"][definition]["properties"]["confidence"]
}

/// Follows a `$ref` to another schema location, if any.
fn resolve<'a>(schema: &'a Value, bounds: &'a Value) -> &'a Value {
    match bounds["$ref"].as_str() {
        Some(reference) => schema
            .pointer(reference.strip_prefix('#').unwrap())
            .unwrap(),
        None => bounds,
    }
}

#[test]
fn cam_confidences_match_each_supported_modern_schema() {
    for schema in CAM_SCHEMAS
        .map(serde_json::from_str::<Value>)
        .map(Result::unwrap)
    {
        let bounds = |name: &str| confidence_bounds(&schema, name);
        check_scalar_confidence(
            Heading::default(),
            Heading {
                confidence: 0,
                ..Default::default()
            },
            bounds("heading"),
        );
        check_scalar_confidence(
            Speed::default(),
            Speed {
                confidence: 0,
                ..Default::default()
            },
            bounds("speed"),
        );
        check_scalar_confidence(
            SteeringWheelAngle::default(),
            SteeringWheelAngle {
                confidence: 0,
                ..Default::default()
            },
            bounds("steering_wheel_angle"),
        );
        check_scalar_confidence(
            Acceleration::default(),
            Acceleration {
                confidence: 103,
                ..Default::default()
            },
            bounds("acceleration_component"),
        );
        check_scalar_confidence(
            YawRate::default(),
            YawRate {
                confidence: 9,
                ..Default::default()
            },
            bounds("yaw_rate"),
        );
        check_scalar_confidence(
            Altitude::default(),
            Altitude {
                confidence: 16,
                ..Default::default()
            },
            bounds("altitude"),
        );
        check_field(
            VehicleLength::default(),
            "confidence",
            bounds("vehicle_length"),
        );
        check_field(Curvature::default(), "confidence", bounds("curvature"));
        for field in ["semi_major", "semi_minor", "semi_major_orientation"] {
            let bounds = &schema["$defs"]["position_confidence_ellipse"]["properties"][field];
            check_field(
                PositionConfidenceEllipse::default(),
                field,
                resolve(&schema, bounds),
            );
        }
    }
}

#[test]
fn speed_and_heading_values_match_supported_schemas() {
    for schema in CAM_SCHEMAS
        .map(serde_json::from_str::<Value>)
        .map(Result::unwrap)
    {
        let defs = &schema["$defs"];
        check_field(
            Speed {
                value: 16383,
                ..Default::default()
            },
            "value",
            &defs["speed"]["properties"]["value"],
        );
        check_field(
            Heading {
                value: 3601,
                ..Default::default()
            },
            "value",
            &defs["heading"]["properties"]["value"],
        );
    }
}

#[test]
fn unavailable_cam_speed_and_heading_are_absent_measurements() {
    let mut cam = CooperativeAwarenessMessage::new(42, 5, Position::default(), 3.0, 0.1);
    {
        let vehicle = cam
            .high_frequency_container
            .basic_vehicle_container_high_frequency
            .as_mut()
            .unwrap();
        vehicle.speed.value = 16383;
        vehicle.heading.value = 3601;
    }

    assert_eq!(cam.speed(), None);
    assert_eq!(cam.heading(), None);

    {
        let vehicle = cam
            .high_frequency_container
            .basic_vehicle_container_high_frequency
            .as_mut()
            .unwrap();
        vehicle.speed.value = 150;
        vehicle.heading.value = 900;
    }
    // 150 cm/s and 900 decidegrees expressed in library units.
    assert_eq!(cam.speed(), Some(1.5));
    assert_eq!(cam.heading(), Some(90.0_f64.to_radians()));
}

#[test]
fn unavailable_denm_event_confidence_is_absent_measurement() {
    let mut denm = DecentralizedEnvironmentalNotificationMessage::default();
    let location = denm.location.get_or_insert_with(Default::default);
    location.event_speed = Some(Speed {
        value: 16383,
        confidence: 127,
    });
    location.event_position_heading = Some(Heading {
        value: 3601,
        confidence: 127,
    });

    assert_eq!(denm.speed(), None);
    assert_eq!(denm.heading(), None);
}

#[test]
fn denm_confidences_match_220_and_230_schemas() {
    for schema in DENM_SCHEMAS
        .map(serde_json::from_str::<Value>)
        .map(Result::unwrap)
    {
        let location = &schema["properties"]["message"]["properties"]["location"]["properties"];
        check_scalar_confidence(
            Speed::default(),
            Speed {
                confidence: 0,
                ..Default::default()
            },
            &location["event_speed"]["properties"]["confidence"],
        );
        check_scalar_confidence(
            Heading::default(),
            Heading {
                confidence: 0,
                ..Default::default()
            },
            &location["event_position_heading"]["properties"]["confidence"],
        );
        check_scalar_confidence(
            AltitudeValue::default(),
            AltitudeValue {
                confidence: 16,
                ..Default::default()
            },
            confidence_bounds(&schema, "altitude"),
        );
        let quality = &schema["$defs"]["information_quality"];
        check_field(
            SituationContainer::default(),
            "information_quality",
            quality,
        );
        check_field(EventPoint::default(), "information_quality", quality);
        assert!(
            serde_json::to_value(SituationContainer {
                information_quality: 8,
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            serde_json::to_value(EventPoint {
                information_quality: 8,
                ..Default::default()
            })
            .is_err()
        );
    }
}

#[test]
fn cpm_confidences_match_210_and_211_schemas() {
    for schema in CPM_SCHEMAS
        .map(serde_json::from_str::<Value>)
        .map(Result::unwrap)
    {
        let bounds = |name: &str| confidence_bounds(&schema, name);
        check_scalar_confidence(
            Angle::default(),
            Angle {
                confidence: 0,
                ..Default::default()
            },
            bounds("angle"),
        );
        check_scalar_confidence(
            Speed::default(),
            Speed {
                confidence: 0,
                ..Default::default()
            },
            bounds("speed"),
        );
        check_scalar_confidence(
            Velocity::default(),
            Velocity {
                confidence: 0,
                ..Default::default()
            },
            bounds("velocity_component"),
        );
        check_scalar_confidence(
            CartesianCoordinate::default(),
            CartesianCoordinate {
                confidence: 0,
                ..Default::default()
            },
            bounds("cartesian_coordinate_with_confidence"),
        );
        check_scalar_confidence(
            ObjectDimension::default(),
            ObjectDimension {
                confidence: 0,
                ..Default::default()
            },
            bounds("object_dimension"),
        );
        check_scalar_confidence(
            Acceleration::default(),
            Acceleration {
                confidence: 103,
                ..Default::default()
            },
            bounds("acceleration_component"),
        );
        check_scalar_confidence(
            CartesianAngularVelocityComponent::default(),
            CartesianAngularVelocityComponent {
                confidence: 8,
                ..Default::default()
            },
            bounds("cartesian_angular_velocity_component"),
        );
        check_scalar_confidence(
            LongitudinalLanePosition::default(),
            LongitudinalLanePosition {
                confidence: 1024,
                ..Default::default()
            },
            bounds("longitudinal_lane_position"),
        );
        let objects = &schema["properties"]["message"]["properties"]["perceived_object_container"]
            ["items"]["properties"];
        check_field(
            PerceivedObject {
                object_perception_quality: Some(15),
                ..Default::default()
            },
            "object_perception_quality",
            &objects["object_perception_quality"],
        );
        assert!(
            serde_json::to_value(PerceivedObject {
                object_perception_quality: Some(16),
                ..Default::default()
            })
            .is_err()
        );
        check_scalar_confidence(
            AccelerationMagnitude::default(),
            AccelerationMagnitude {
                confidence: 103,
                ..Default::default()
            },
            &objects["acceleration"]["properties"]["polar_acceleration"]["properties"]["acceleration_magnitude"]
                ["properties"]["confidence"],
        );
        let classification = ObjectClassification {
            object_class: ObjectClass::Vehicle(5),
            confidence: 101,
        };
        check_field(
            classification.clone(),
            "confidence",
            &objects["classification"]["items"]["properties"]["confidence"],
        );
        assert!(
            serde_json::to_value(ObjectClassification {
                confidence: 0,
                ..classification
            })
            .is_err()
        );
        let properties = &schema["properties"]["message"]["properties"];
        let region = &properties["perception_region_container"]["items"]["properties"]["perception_region_confidence"];
        check_field(
            PerceptionRegion::default(),
            "perception_region_confidence",
            region,
        );
        assert!(
            serde_json::to_value(PerceptionRegion {
                perception_region_confidence: 0,
                ..Default::default()
            })
            .is_err()
        );
        let sensor = SensorInformation {
            perception_region_confidence: Some(101),
            ..Default::default()
        };
        check_field(
            sensor,
            "perception_region_confidence",
            &properties["sensor_information_container"]["items"]["properties"]["perception_region_confidence"],
        );
        assert!(
            serde_json::to_value(SensorInformation {
                perception_region_confidence: Some(0),
                ..Default::default()
            })
            .is_err()
        );
    }
}

#[test]
fn legacy_optional_confidences_keep_absence_and_validate_present_values() {
    let schema: Value =
        serde_json::from_str(include_str!("../../schema/cam/cam_schema_1-1-3.json")).unwrap();
    let properties = &schema["properties"]["message"]["properties"];
    let high = &properties["high_frequency_container"]["properties"]["confidence"]["properties"];
    for field in [
        "heading",
        "speed",
        "vehicle_length",
        "yaw_rate",
        "longitudinal_acceleration",
        "curvature",
        "lateral_acceleration",
        "vertical_acceleration",
    ] {
        let mut fixture = json!({});
        fixture[field] = high[field]
            .get("default")
            .cloned()
            .unwrap_or(high[field]["maximum"].clone());
        check_field(
            serde_json::from_value::<HighFrequencyConfidence>(fixture).unwrap(),
            field,
            &high[field],
        );
    }
    let basic = &properties["basic_container"]["properties"]["confidence"]["properties"];
    check_field(
        PositionConfidence {
            altitude: Some(15),
            ..Default::default()
        },
        "altitude",
        &basic["altitude"],
    );
    for field in [
        "semi_major_confidence",
        "semi_minor_confidence",
        "semi_major_orientation",
    ] {
        let bounds = &basic["position_confidence_ellipse"]["properties"][field];
        let mut fixture = json!({});
        fixture[field] = bounds["default"].clone();
        check_field(
            serde_json::from_value::<LegacyEllipse>(fixture).unwrap(),
            field,
            bounds,
        );
    }
    let absent: HighFrequencyConfidence = serde_json::from_str("{}").unwrap();
    assert_eq!(serde_json::to_value(absent).unwrap(), json!({}));
    let sensor: SensorInformation =
        serde_json::from_str(r#"{"sensor_id":1,"sensor_type":0,"shadowing_applies":false}"#)
            .unwrap();
    assert!(sensor.perception_region_confidence.is_none());
}

#[test]
fn constructors_emit_unavailable_confidence_not_false_precision() {
    let cam = CooperativeAwarenessMessage::new(42, 5, Position::default(), 3.0, 0.1);
    let vehicle = cam
        .high_frequency_container
        .basic_vehicle_container_high_frequency
        .as_ref()
        .unwrap();
    assert_eq!(vehicle.heading.confidence, 127);
    assert_eq!(vehicle.speed.confidence, 127);
    assert_eq!(
        cam.basic_container.reference_position.altitude.confidence,
        15
    );
    assert_eq!(
        cam.basic_container
            .reference_position
            .position_confidence_ellipse
            .semi_major,
        4095
    );
    let timestamp = libits::now();
    let denm = Exchange::create_denm(
        timestamp,
        &Configuration::default(),
        97,
        Some(0),
        &mut SequenceNumber::new(u16::MAX.into()),
        &cam,
        Vec::new(),
    );
    let id = denm.management.action_id.clone();
    let mut updated = denm.update(timestamp + 1, &cam);
    assert_eq!(updated.management.action_id, id);
    let location = updated.location.as_ref().unwrap();
    assert_eq!(location.event_speed.as_ref().unwrap().confidence, 127);
    assert_eq!(
        location.event_position_heading.as_ref().unwrap().confidence,
        127
    );
    let location = updated.location.as_mut().unwrap();
    location.event_speed.as_mut().unwrap().confidence = 100;
    location.event_position_heading.as_mut().unwrap().confidence = 1;
    let updated = updated.update(timestamp + 2, &cam);
    assert_eq!(updated.management.action_id, id);
    let location = updated.location.as_ref().unwrap();
    assert_eq!(location.event_speed.as_ref().unwrap().confidence, 100);
    assert_eq!(
        location.event_position_heading.as_ref().unwrap().confidence,
        1
    );
    let envelope = Exchange::new(
        "confidence-test".into(),
        timestamp,
        "2.3.0".into(),
        Vec::new(),
        None,
        Message::DENM(updated),
    );
    let json = serde_json::to_value(envelope).unwrap();
    assert!(json.get("path").is_none());
}

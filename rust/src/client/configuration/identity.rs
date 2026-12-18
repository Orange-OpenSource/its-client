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
use crate::client::configuration::configuration_error::ConfigurationError;
#[cfg(feature = "mobility")]
use crate::client::configuration::configuration_error::ConfigurationError::TypeError;
use crate::client::configuration::configuration_error::ConfigurationError::{
    FileNotFound, InvalidFileType,
};
use crate::client::configuration::{Configuration, get_mandatory_string, pick_mandatory_section};
use log::{info, warn};
use serde::Deserialize;
use std::fs;

#[derive(Deserialize)]
struct Identity {
    #[serde(alias = "psk-identity")]
    username: String,
    #[serde(alias = "psk-secret-key")]
    password: String,
    #[serde(alias = "iot3-id")]
    id: String,
}

/// Overrides the [Configuration] parts related to service access
///
/// This function will:
/// - override the credentials attributes
/// - suffix the id attributes (MQTT client_id for example)
/// in all relevant configuration structures.
///
/// The username, password and id suffix will be read from the file provided through the
/// `identity.file` field in the INI configuration file (see [example/config.ini]).
///
/// The file must content a single JSON object with these three fields.
/// Example:
///  ```json
///   {
///     "id": "192837465",
///     "username": "zqsdfguiqjoizhfze57451zg5f4",
///     "password": "86e16f35a59311780627630d9357fbabe11dbd71f7c9ce662402cb846c5c24f0"
///   }
///   ```
pub(crate) fn override_with_identity(
    toml_configuration: &mut toml::Table,
    configuration: &mut Configuration,
) -> Result<(), ConfigurationError> {
    match pick_mandatory_section("identity", toml_configuration) {
        Ok(identity) => {
            let file_name = get_mandatory_string(None, "file", &identity)?;

            match fs::read_to_string(&file_name) {
                Ok(json_str) => match serde_json::from_str::<Identity>(&json_str) {
                    Ok(identity) => do_override(identity, configuration),
                    Err(e) => {
                        warn!("{}", e);
                        Err(InvalidFileType(file_name))
                    }
                },
                Err(err) => {
                    warn!("{}", err);
                    Err(FileNotFound(file_name))
                }
            }
        }
        Err(error) => {
            info!(
                "No identity section found, using credentials from dedicated sections: {}",
                error
            );
            Ok(())
        }
    }
}

fn do_override(
    identity: Identity,
    configuration: &mut Configuration,
) -> Result<(), ConfigurationError> {
    let current_client_id = configuration.mqtt.mqtt_options.client_id().to_string();
    configuration
        .mqtt
        .mqtt_options
        .set_client_id(format!("{}_{}", current_client_id, identity.id));
    configuration.mqtt.mqtt_options.set_credentials(
        identity.username.clone(),
        identity.password.as_bytes().to_vec(),
    );

    #[cfg(feature = "mobility")]
    {
        configuration.mobility.source_uuid = configuration.mqtt.mqtt_options.client_id();

        if let Ok(as_u32) = identity.id.parse::<u32>() {
            configuration.mobility.station_id = as_u32;
        } else {
            return Err(TypeError("identity.id", "u32"));
        }
    }

    #[cfg(feature = "telemetry")]
    {
        configuration.telemetry.username = Some(identity.username);
        configuration.telemetry.password = Some(identity.password);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "mobility")]
    use crate::client::configuration::MobilityConfiguration;
    #[cfg(feature = "telemetry")]
    use crate::client::configuration::TelemetryConfiguration;
    use crate::client::configuration::mqtt_configuration::MqttConfiguration;
    use rumqttc::{Broker, ConnectAuth, MqttOptions, MqttOptionsBuilder};
    use std::str::FromStr;

    #[test]
    fn missing_section_returns_ok() {
        let toml_str = r#"
        [not_identity]
        file="/dev/null"
        "#;
        let mut toml_cfg =
            toml::Table::from_str(toml_str).expect("Failed to create TOM configuration");
        let mut configuration = Configuration::default();

        let result = override_with_identity(&mut toml_cfg, &mut configuration);

        assert!(result.is_ok());
    }

    #[test]
    fn mqtt_client_id_is_suffixed() {
        let identity = Identity {
            id: "192837465".to_string(),
            username: "user".to_string(),
            password: "passwd".to_string(),
        };
        let mut configuration = Configuration {
            mqtt: MqttConfiguration {
                mqtt_options: MqttOptions::new("com_test".to_string(), Broker::from("localhost")),
                publish_options: None,
            },
            custom_settings: None,
            ..Default::default()
        };

        let result = do_override(identity, &mut configuration);

        assert!(result.is_ok());
        assert_eq!(
            configuration.mqtt.mqtt_options.client_id(),
            "com_test_192837465"
        );
    }

    #[test]
    fn mqtt_credentials_are_overridden() {
        let identity = Identity {
            id: "192837465".to_string(),
            username: "user".to_string(),
            password: "passwd".to_string(),
        };
        let mut configuration = Configuration {
            mqtt: MqttConfiguration {
                mqtt_options: MqttOptionsBuilder::new(
                    "com_test".to_string(),
                    Broker::from("localhost"),
                )
                .username("john")
                .password("d0e!")
                .build(),
                publish_options: None,
            },
            custom_settings: None,
            ..Default::default()
        };

        let result = do_override(identity, &mut configuration);

        assert!(result.is_ok());
        assert_eq!(
            configuration.mqtt.mqtt_options.auth(),
            &ConnectAuth::UsernamePassword {
                username: "user".to_string(),
                password: "passwd".as_bytes().into()
            }
        )
    }

    #[test]
    #[cfg(feature = "mobility")]
    fn source_uuid_is_suffixed_client_id() {
        let identity = Identity {
            id: "192837465".to_string(),
            username: "user".to_string(),
            password: "passwd".to_string(),
        };
        let mut configuration = Configuration {
            mqtt: MqttConfiguration {
                mqtt_options: MqttOptions::new("com_test".to_string(), Broker::from("localhost")),
                publish_options: None,
            },
            mobility: MobilityConfiguration {
                source_uuid: "0836656565".to_string(),
                ..Default::default()
            },
            custom_settings: None,
            ..Default::default()
        };

        let result = do_override(identity, &mut configuration);

        assert!(result.is_ok());
        assert_eq!(
            configuration.mobility.source_uuid,
            configuration.mqtt.mqtt_options.client_id()
        );
    }

    #[test]
    #[cfg(feature = "mobility")]
    fn station_id_is_overridden() {
        let identity = Identity {
            id: "192837465".to_string(),
            username: "user".to_string(),
            password: "passwd".to_string(),
        };
        let mut configuration = Configuration {
            mqtt: MqttConfiguration {
                mqtt_options: MqttOptions::new("com_test".to_string(), Broker::from("localhost")),
                publish_options: None,
            },
            mobility: MobilityConfiguration {
                station_id: 8366565,
                ..Default::default()
            },
            custom_settings: None,
            ..Default::default()
        };

        let result = do_override(identity, &mut configuration);

        assert!(result.is_ok());
        assert_eq!(configuration.mobility.station_id, 192837465);
    }

    #[test]
    #[cfg(feature = "telemetry")]
    fn telemetry_credentials_are_overridden() {
        let identity = Identity {
            id: "192837465".to_string(),
            username: "user".to_string(),
            password: "passwd".to_string(),
        };
        let mut configuration = Configuration {
            mqtt: MqttConfiguration {
                mqtt_options: MqttOptions::new("com_test".to_string(), Broker::from("localhost")),
                publish_options: None,
            },
            telemetry: TelemetryConfiguration {
                username: Some("john".to_string()),
                password: Some("d0e!".to_string()),
                ..Default::default()
            },
            custom_settings: None,
            ..Default::default()
        };

        let result = do_override(identity, &mut configuration);

        assert!(result.is_ok());
        assert_eq!(configuration.telemetry.username, Some("user".to_string()));
        assert_eq!(configuration.telemetry.password, Some("passwd".to_string()));
    }

    #[test]
    #[cfg(feature = "mobility")]
    fn too_big_integer_for_station_id_raises_err() {
        let identity = Identity {
            id: "1928374656548".to_string(),
            username: "user".to_string(),
            password: "passwd".to_string(),
        };
        let mut configuration = Configuration {
            mqtt: MqttConfiguration {
                mqtt_options: MqttOptions::new("com_test".to_string(), Broker::from("localhost")),
                publish_options: None,
            },
            mobility: MobilityConfiguration {
                station_id: 8366565,
                ..Default::default()
            },
            custom_settings: None,
            ..Default::default()
        };

        let result = do_override(identity, &mut configuration);

        assert!(result.is_err());
    }
}

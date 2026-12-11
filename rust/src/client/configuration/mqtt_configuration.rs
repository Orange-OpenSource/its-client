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
use crate::client::configuration::configuration_error::ConfigurationError::NoPassword;
use crate::client::configuration::{
    get_mandatory_integer, get_mandatory_string, get_optional_boolean, get_optional_integer,
    get_optional_string,
};
use crate::transport::mqtt::configure_transport;
use rumqttc::MqttOptions;
use std::ops::Deref;

/// Represents the MQTT configuration.
///
/// This struct hold the configuration information for either:
/// - a single broker to both subscribe and publish
/// - two brokers, one to subscribe to, one to publish to
///
/// _Note that despite being called `subscribe`, if set alone, this subsection configuration will
/// also be used for publishing if no `publish` subsection is set_
///
/// **Examples**
///
/// 1. Single broker
///    You can either use the pain old `mqtt` section or the `subscribe` subsection
///
///    ```toml
///    [mqtt]
///    client_id = "my_client_id"
///    host = "domain.ext"
///    port = 1883
///    ```
///
///    is equivalent to
///
///    ```toml
///    [mqtt.subscribe]
///    client_id = "my_client_id"
///    host = "domain.ext"
///    port = 1883
///    ```
///
/// 2. Dual broker configuration
///
///    ```toml
///    [mqtt.subscribe]
///    client_id = "my_client_id"
///    host = "domain.ext"
///    port = 1883
///
///    [mqtt.publish]
///    client_id = "my_client_id"
///    host = "anotherdomain.ext"
///    port = 1884
///    ```
#[derive(Clone, Debug)]
pub struct MqttConfiguration {
    pub mqtt_options: MqttOptions,
    pub publish_options: Option<MqttOptions>,
}

impl MqttConfiguration {
    pub fn set_mqtt_credentials(&mut self, username: &str, password: &str) {
        self.mqtt_options
            .set_credentials(username.to_string(), password.as_bytes().to_vec());
    }
}

impl Default for MqttConfiguration {
    fn default() -> Self {
        Self {
            mqtt_options: MqttOptions::new("default_client", ("localhost", 1883)),
            publish_options: None,
        }
    }
}

/// Connection timeout used when the optional `connection_timeout` field is absent.
const DEFAULT_CONNECTION_TIMEOUT_SECS: u64 = 10;
/// Maximum packet size used when the optional `max_packet_size` field is absent.
const DEFAULT_MAX_PACKET_SIZE: u32 = 10_000;

impl TryFrom<&toml::Table> for MqttConfiguration {
    type Error = ConfigurationError;

    /// Tries to create an `MqttConfiguration` from the given properties.
    ///
    /// Every field that is present must be parseable: a malformed value is an
    /// error, never a silent fallback to the default. Only an absent optional
    /// field falls back to its documented default.
    ///
    /// # Arguments
    ///
    /// * `properties` - Properties to create the configuration from.
    ///
    /// # Returns
    ///
    /// A result containing the `MqttConfiguration` or an error.
    fn try_from(properties: &toml::Table) -> Result<Self, Self::Error> {
        let (mqtt_options, publish_options) = match properties.get("subscribe") {
            Some(toml::Value::Table(table)) => {
                let subscribe_options = mqtt_options_try_from_toml(table)?;
                let publish_options = match properties.get("publish") {
                    Some(toml::Value::Table(table)) => Some(mqtt_options_try_from_toml(table)?),
                    Some(_) => {
                        return Err(ConfigurationError::TypeError("mqtt.publish", "toml::Table"));
                    }
                    None => None,
                };
                (subscribe_options, publish_options)
            }
            Some(_) => {
                return Err(ConfigurationError::TypeError(
                    "mqtt.subscribe",
                    "toml::Table",
                ));
            }
            None => (mqtt_options_try_from_toml(properties)?, None),
        };

        Ok(Self {
            mqtt_options,
            publish_options,
        })
    }
}

impl Deref for MqttConfiguration {
    type Target = MqttOptions;

    /// Dereferences the `MqttConfiguration` to `MqttOptions`.
    ///
    /// # Returns
    ///
    /// A reference to the `MqttOptions`.
    fn deref(&self) -> &Self::Target {
        &self.mqtt_options
    }
}

fn mqtt_options_try_from_toml(properties: &toml::Table) -> Result<MqttOptions, ConfigurationError> {
    let host = get_mandatory_string(None, "host", properties)?;
    let port = get_mandatory_integer::<u16>(None, "port", properties)?;
    let mut mqtt_options = MqttOptions::new(
        get_mandatory_string(None, "client_id", properties)?,
        (host, port),
    );
    let max_packet_size = get_optional_integer::<u32>(None, "max_packet_size", properties)?
        .unwrap_or(DEFAULT_MAX_PACKET_SIZE);
    mqtt_options.set_max_packet_size(Some(max_packet_size));

    if let Some(username) = get_optional_string(None, "username", properties)? {
        if let Some(password) = get_optional_string(None, "password", properties)? {
            mqtt_options.set_credentials(username, password);
        } else {
            return Err(NoPassword);
        }
    }
    let connection_timeout = get_optional_integer::<u64>(None, "connection_timeout", properties)?
        .unwrap_or(DEFAULT_CONNECTION_TIMEOUT_SECS);
    mqtt_options.set_connect_timeout(std::time::Duration::from_secs(connection_timeout));

    let use_tls = get_optional_boolean(None, "use_tls", properties)?.unwrap_or_default();
    let use_websocket =
        get_optional_boolean(None, "use_websocket", properties)?.unwrap_or_default();

    let ca_file = get_optional_string(None, "ca_file", properties)?;
    let cert_file = get_optional_string(None, "cert_file", properties)?;
    let key_file = get_optional_string(None, "key_file", properties)?;

    configure_transport(
        use_tls,
        use_websocket,
        &mut mqtt_options,
        ca_file,
        cert_file,
        key_file,
    );

    Ok(mqtt_options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    macro_rules! load_toml_table {
        ($str_conf: expr) => {
            toml::Table::from_str($str_conf).expect("Failed to load TOML configuration")
        };
    }

    #[test]
    fn dual_broker_configuration() {
        let properties = load_toml_table!(
            r#"
            [subscribe]
    client_id = "subscribe_id"
    host = "localhost"
    port = 1883

    [publish]
    client_id = "publish_id"
    host = "notlocal.host"
    port = 1884
    "#
        );

        let config = MqttConfiguration::try_from(&properties).unwrap();

        assert_eq!(config.mqtt_options.client_id(), "subscribe_id");
        assert_eq!(
            format!(
                "{}:{}",
                config.mqtt_options.broker().tcp_address().unwrap().0,
                config.mqtt_options.broker().tcp_address().unwrap().1
            ),
            "localhost:1883"
        );

        assert!(config.publish_options.is_some());
        let publish_options = config.publish_options.unwrap();
        assert_eq!(publish_options.client_id(), "publish_id");
        assert_eq!(
            format!(
                "{}:{}",
                publish_options.broker().tcp_address().unwrap().0,
                publish_options.broker().tcp_address().unwrap().1
            ),
            "notlocal.host:1884"
        );
    }

    #[test]
    fn only_publish_returns_error() {
        let properties = load_toml_table!(
            r#"
            [publish]
    client_id = "publish_id"
    host = "localhost"
    port = 1883
    "#
        );

        let config = MqttConfiguration::try_from(&properties);

        assert!(config.is_err());
    }

    #[test]
    fn only_subscribe_gives_publish_none() {
        let properties = load_toml_table!(
            r#"
            [subscribe]
    client_id = "subscribe_id"
    host = "localhost"
    port = 1883
    "#
        );

        let config = MqttConfiguration::try_from(&properties).unwrap();

        assert_eq!(config.mqtt_options.client_id(), "subscribe_id");
        assert_eq!(
            format!(
                "{}:{}",
                config.mqtt_options.broker().tcp_address().unwrap().0,
                config.mqtt_options.broker().tcp_address().unwrap().1
            ),
            "localhost:1883"
        );

        assert!(config.publish_options.is_none());
    }

    #[test]
    fn mqtt_configuration_from_valid_properties() {
        let properties = load_toml_table!(
            r#"
    client_id = "test_client"
    host = "localhost"
    port = 1883
    "#
        );

        let config = MqttConfiguration::try_from(&properties).unwrap();

        assert_eq!(config.mqtt_options.client_id(), "test_client");
        assert_eq!(
            format!(
                "{}:{}",
                config.mqtt_options.broker().tcp_address().unwrap().0,
                config.mqtt_options.broker().tcp_address().unwrap().1
            ),
            "localhost:1883"
        );
    }

    #[test]
    fn mqtt_configuration_missing_mandatory_fields() {
        let properties = load_toml_table!(
            r#"
            host = "localhost"
            port = "1883"
        "#
        );

        let result = MqttConfiguration::try_from(&properties);

        assert!(result.is_err());
    }

    /// An optional field that is present must be parseable: a malformed
    /// value is a configuration error, never a silent fallback.
    #[test]
    fn mqtt_configuration_rejects_malformed_optional_fields() {
        for (key, value) in [
            ("max_packet_size", "not_a_number"),
            ("connection_timeout", "60s"),
            ("use_tls", "yes"),
            ("use_websocket", "1"),
        ] {
            let toml_str = format!(
                r#"
                client_id = "test_client"
                host = "localhost"
                port = 1883
                username = "user"
                password = "pass"
                {key} = "{value}"
                "#
            );
            let properties = load_toml_table!(&toml_str);

            let result = MqttConfiguration::try_from(&properties);

            assert!(result.is_err(), "malformed {key} = {value} accepted");
        }
    }

    #[test]
    fn mqtt_configuration_reads_optionals() {
        let properties = load_toml_table!(
            r#"
            client_id = "test_client"
            host = "localhost"
            port = 1883
            username = "user"
            password = "pass"
            max_packet_size = 262144
            connection_timeout = 60
        "#
        );

        let config = MqttConfiguration::try_from(&properties).unwrap();

        assert_eq!(config.mqtt_options.max_packet_size(), Some(262144));
        assert_eq!(
            config.mqtt_options.connect_timeout(),
            std::time::Duration::from_secs(60)
        );
    }

    #[test]
    fn mqtt_configuration_defaults_optionals_when_absent() {
        let properties = load_toml_table!(
            r#"
            client_id = "test_client"
            host = "localhost"
            port = 1883
            username = "user"
            password = "pass"
        "#
        );

        let config = MqttConfiguration::try_from(&properties).unwrap();

        assert_eq!(config.mqtt_options.max_packet_size(), Some(10_000));
        assert_eq!(
            config.mqtt_options.connect_timeout(),
            std::time::Duration::from_secs(10)
        );
    }

    #[test]
    fn mqtt_configuration_with_credentials() {
        let properties = load_toml_table!(
            r#"
            client_id = "test_client"
            host = "localhost"
            port = 1883
            username = "user"
            password = "pass"
        "#
        );

        let config = MqttConfiguration::try_from(&properties).unwrap();

        assert_eq!(
            config.mqtt_options.auth(),
            &rumqttc::ConnectAuth::UsernamePassword {
                username: "user".to_string(),
                password: "pass".to_string().into(),
            }
        );
    }

    #[test]
    fn mqtt_configuration_missing_password() {
        let properties = load_toml_table!(
            r#"
            client_id = "test_client"
            host = "localhost"
            port = 1883
            username = "user"
        "#
        );

        let result = MqttConfiguration::try_from(&properties);

        assert!(matches!(result, Err(NoPassword)));
    }

    #[test]
    fn mqtt_configuration_with_tls_and_websocket() {
        let properties = load_toml_table!(
            r#"
            client_id = "test_client"
            host = "localhost"
            port = 1883
            use_tls = true
            use_websocket = true
        "#
        );

        let config = MqttConfiguration::try_from(&properties).unwrap();

        assert!(matches!(
            config.mqtt_options.transport(),
            rumqttc::Transport::Wss(_)
        ));
    }

    #[test]
    fn mqtt_configuration_with_tls_no_websocket() {
        let properties = load_toml_table!(
            r#"
            client_id = "test_client"
            host = "localhost"
            port = 1883
            use_tls = true
            use_websocket = false
        "#
        );

        let config = MqttConfiguration::try_from(&properties).unwrap();

        assert!(matches!(
            config.mqtt_options.transport(),
            rumqttc::Transport::Tls(_)
        ));
    }

    #[test]
    fn mqtt_configuration_with_websocket_no_tls() {
        let properties = load_toml_table!(
            r#"
            client_id = "test_client"
            host = "localhost"
            port = 1883
            use_tls = false
            use_websocket = true
        "#
        );

        let config = MqttConfiguration::try_from(&properties).unwrap();

        assert!(matches!(
            config.mqtt_options.transport(),
            rumqttc::Transport::Ws
        ));
    }

    #[test]
    fn mqtt_configuration_without_tls_and_websocket() {
        let properties = load_toml_table!(
            r#"
            client_id = "test_client"
            host = "localhost"
            port = 1883
            use_tls = false
            use_websocket = false
        "#
        );

        let config = MqttConfiguration::try_from(&properties).unwrap();

        assert!(matches!(
            config.mqtt_options.transport(),
            rumqttc::Transport::Tcp
        ));
    }

    #[test]
    fn set_mqtt_credentials_test() {
        let properties = load_toml_table!(
            r#"
            client_id = "test_client"
            host = "localhost"
            port = 1883
        "#
        );
        let mut mqtt_configuration = MqttConfiguration::try_from(&properties).unwrap();

        mqtt_configuration.set_mqtt_credentials("testuser", "testpass");

        assert_eq!(
            mqtt_configuration.mqtt_options.auth(),
            &rumqttc::ConnectAuth::UsernamePassword {
                username: "testuser".to_string(),
                password: "testpass".to_string().into(),
            }
        );
    }
}

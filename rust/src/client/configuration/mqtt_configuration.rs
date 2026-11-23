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
#[derive(Clone, Debug)]
pub struct MqttConfiguration {
    pub mqtt_options: MqttOptions,
}

impl Default for MqttConfiguration {
    fn default() -> Self {
        Self {
            mqtt_options: MqttOptions::new("default_client", ("localhost", 1883)),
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

        let connection_timeout =
            get_optional_integer::<u64>(None, "connection_timeout", properties)?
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
        Ok(Self { mqtt_options })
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
            [mqtt]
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

    #[cfg(feature = "identity")]
    #[test]
    fn suffix_client_id_changes_only_client_id() {
        let mut properties = create_properties();
        properties.insert("username", "user".to_string());
        properties.insert("password", "pass".to_string());
        let mut config = MqttConfiguration::try_from(&properties).unwrap();
        config.mqtt_options.set_keep_alive(60);
        config.mqtt_options.set_clean_start(false);
        config
            .mqtt_options
            .set_connect_timeout(std::time::Duration::from_secs(17));
        config.mqtt_options.set_request_channel_capacity(11);
        config
            .mqtt_options
            .set_pending_throttle(std::time::Duration::from_millis(123));
        config.mqtt_options.set_ack_mode(rumqttc::AckMode::Manual);
        config.mqtt_options.set_receive_maximum(Some(7));
        config.mqtt_options.set_max_packet_size(Some(4096));
        config.mqtt_options.set_topic_alias_max(Some(9));
        config.mqtt_options.set_request_response_info(Some(128));
        config.mqtt_options.set_request_problem_info(None);
        let initial_client_id = config.mqtt_options.client_id();
        let initial_broker_address = config
            .mqtt_options
            .broker()
            .tcp_address()
            .map(|(host, port)| (host.to_string(), port));
        let initial_auth = config.mqtt_options.auth().clone();
        let initial_keep_alive = config.mqtt_options.keep_alive();
        let initial_clean_start = config.mqtt_options.clean_start();
        let initial_connect_timeout = config.mqtt_options.connect_timeout();
        let initial_request_channel_capacity = config.mqtt_options.request_channel_capacity();
        let initial_pending_throttle = config.mqtt_options.pending_throttle();
        let initial_ack_mode = config.mqtt_options.ack_mode();
        let initial_receive_maximum = config.mqtt_options.receive_maximum();
        let initial_max_packet_size = config.mqtt_options.max_packet_size();
        let initial_topic_alias_max = config.mqtt_options.topic_alias_max();
        let initial_request_response_info = config.mqtt_options.request_response_info();
        let initial_request_problem_info = config.mqtt_options.request_problem_info();

        config
            .mqtt_options
            .set_client_id(format!("{}-{}", initial_client_id, "suffix"));

        assert_ne!(config.mqtt_options.client_id(), initial_client_id);
        assert_eq!(
            config.mqtt_options.client_id(),
            format!("{}-{}", initial_client_id, "suffix")
        );
        assert_eq!(
            config
                .mqtt_options
                .broker()
                .tcp_address()
                .map(|(host, port)| (host.to_string(), port)),
            initial_broker_address
        );
        assert_eq!(config.mqtt_options.auth(), &initial_auth);
        assert_eq!(config.mqtt_options.keep_alive(), initial_keep_alive);
        assert_eq!(config.mqtt_options.clean_start(), initial_clean_start);
        assert_eq!(
            config.mqtt_options.connect_timeout(),
            initial_connect_timeout
        );
        assert_eq!(
            config.mqtt_options.request_channel_capacity(),
            initial_request_channel_capacity
        );
        assert_eq!(
            config.mqtt_options.pending_throttle(),
            initial_pending_throttle
        );
        assert_eq!(config.mqtt_options.ack_mode(), initial_ack_mode);
        assert_eq!(
            config.mqtt_options.receive_maximum(),
            initial_receive_maximum
        );
        assert_eq!(
            config.mqtt_options.max_packet_size(),
            initial_max_packet_size
        );
        assert_eq!(
            config.mqtt_options.topic_alias_max(),
            initial_topic_alias_max
        );
        assert_eq!(
            config.mqtt_options.request_response_info(),
            initial_request_response_info
        );
        assert_eq!(
            config.mqtt_options.request_problem_info(),
            initial_request_problem_info
        );
    }
}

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

use base64::Engine;
use ini::Properties;
use std::string::ToString;

use crate::client::configuration::configuration_error::ConfigurationError;
use crate::client::configuration::{get_mandatory_from_properties, get_optional_from_properties};

pub(crate) const TELEMETRY_SECTION: &str = "telemetry";

/// OpenTelemetry configuration
///
/// Ini configuration example:
/// ```ini
/// [telemetry]
/// ; IP or hostname of the OTLP collector
/// host="otlp.company.com"
/// ; Port of the OTLP collector
/// port=14125
/// ; Optionnal, defaults to v1/traces
/// path="custom/v1/traces"
/// ; Optionnal, defaults to 2048
/// batch_size=1024
///```
#[derive(Clone, Debug, Default)]
pub struct TelemetryConfiguration {
    pub host: String,
    pub port: u16,
    pub use_tls: bool,
    pub path: String,
    pub batch_size: usize,
    pub(crate) username: Option<String>,
    pub(crate) password: Option<String>,
}

/// OTLP collector path used when the optional `path` field is absent.
pub(crate) const DEFAULT_PATH: &str = "v1/traces";
/// Batch size used when the optional `batch_size` field is absent.
const DEFAULT_BATCH_SIZE: usize = 2048;

impl TelemetryConfiguration {
    pub(crate) fn basic_auth_header(&self) -> Option<String> {
        if let (Some(username), Some(password)) = (&self.username, &self.password) {
            let raw = format!("{username}:{password}");
            let as_b64 = base64::prelude::BASE64_STANDARD.encode(raw.as_bytes());
            Some(format!("Basic {as_b64}"))
        } else {
            None
        }
    }
}

impl TryFrom<&Properties> for TelemetryConfiguration {
    type Error = ConfigurationError;

    /// Every field that is present must be parseable: a malformed value is an
    /// error, never a silent fallback to the default. Only an absent optional
    /// field falls back to its documented default.
    fn try_from(properties: &Properties) -> Result<Self, Self::Error> {
        let path = get_optional_from_properties::<String>("path", properties)?
            .unwrap_or_else(|| DEFAULT_PATH.to_string());
        let batch_size = get_optional_from_properties::<usize>("batch_size", properties)?
            .unwrap_or(DEFAULT_BATCH_SIZE);

        let (username, password) =
            match get_optional_from_properties::<String>("username", properties)? {
                Some(username) => {
                    let password = get_optional_from_properties::<String>("password", properties)?;
                    (Some(username), password)
                }
                None => (None, None),
            };

        let s = TelemetryConfiguration {
            host: get_mandatory_from_properties::<String>("host", properties)?,
            port: get_mandatory_from_properties::<u16>("port", properties)?,
            use_tls: get_mandatory_from_properties::<bool>("use_tls", properties)?,
            path,
            batch_size,
            username,
            password,
        };
        Ok(s)
    }
}

#[cfg(test)]
mod test {
    use crate::client::configuration::telemetry_configuration::TelemetryConfiguration;
    use ini::Ini;

    const EXHAUSTIVE_TELEMETRY_CONF: &str = r#"
[telemetry]
host="tel.emetry.com"
port=1234
use_tls=false
path="unusual/v1/traces"
batch_size=4096
username=username
password=password
"#;

    const MINIMAL_TELEMETRY_CONF: &str = r#"
[telemetry]
host="tele.metry.com"
port=443
use_tls=true
"#;

    #[test]
    fn values_are_read_from_conf() {
        let ini =
            Ini::load_from_str(EXHAUSTIVE_TELEMETRY_CONF).expect("Failed to load string as Ini");

        let telemetry_conf =
            TelemetryConfiguration::try_from(ini.section(Some("telemetry")).unwrap());

        let telemetry_conf =
            telemetry_conf.expect("Failed to create TelemetryConfiguration from config");
        assert_eq!("tel.emetry.com", telemetry_conf.host);
        assert_eq!(1234, telemetry_conf.port);
        assert!(!telemetry_conf.use_tls);
        assert_eq!("unusual/v1/traces", telemetry_conf.path);
        assert_eq!(4096, telemetry_conf.batch_size);
        assert_eq!(Some("username".to_string()), telemetry_conf.username);
        assert_eq!(Some("password".to_string()), telemetry_conf.password);
    }

    #[test]
    fn default_values() {
        let ini = Ini::load_from_str(MINIMAL_TELEMETRY_CONF).expect("Failed to load string as Ini");

        let telemetry_conf =
            TelemetryConfiguration::try_from(ini.section(Some("telemetry")).unwrap());

        let telemetry_conf =
            telemetry_conf.expect("Failed to create TelemetryConfiguration from config");
        assert_eq!("tele.metry.com", telemetry_conf.host);
        assert_eq!(443, telemetry_conf.port);
        assert!(telemetry_conf.use_tls);
        assert_eq!("v1/traces", telemetry_conf.path);
        assert_eq!(2048, telemetry_conf.batch_size);
        assert_eq!(None, telemetry_conf.username);
        assert_eq!(None, telemetry_conf.password);
    }

    /// An optional field that is present must be parseable: a malformed
    /// value is a configuration error, never a silent fallback or a panic.
    #[test]
    fn malformed_optionals_are_configuration_errors() {
        for (key, value) in [
            ("batch_size", "many"),
            ("batch_size", "-1"),
            ("use_tls", "yes"),
            ("username", 42.to_string().as_str()),
        ] {
            let conf = format!(
                r#"
[telemetry]
host="tele.metry.com"
port=443
{key}={value}
"#
            );
            let ini = Ini::load_from_str(&conf).expect("Failed to load string as Ini");
            assert!(
                TelemetryConfiguration::try_from(ini.section(Some("telemetry")).unwrap()).is_err(),
                "malformed {key} = {value} accepted"
            );
        }
    }
}

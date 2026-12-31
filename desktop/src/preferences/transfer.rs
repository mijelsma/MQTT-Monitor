use super::*;
use serde_json::Value;

const FORMAT: &str = "MQTT Monitor";
const VERSION: u32 = 1;
const LOCAL_BROKER_FIELDS: [&str; 5] = [
    "password",
    "password_ref",
    "client_key",
    "client_certificate",
    "root_ca",
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsExport {
    format: String,
    version: u32,
    settings: Value,
}

impl Preferences {
    pub fn export_settings(&self, path: &Path) -> Result<()> {
        if let Ok(store) = PreferenceStore::open() {
            ensure!(
                path != store.path()
                    && !matches!(
                        (path.canonicalize(), store.path().canonicalize()),
                        (Ok(a), Ok(b)) if a == b
                    ),
                tr("Choose a different file for the export.")
            );
        }
        let mut settings = serde_json::to_value(self)?;
        let object = settings
            .as_object_mut()
            .expect("preferences serialize as an object");
        for key in [
            "active",
            "connected_brokers",
            "startup_connection",
            "check_updates",
            "beta_updates",
        ] {
            object.remove(key);
        }
        for broker in settings["brokers"].as_array_mut().expect("broker list") {
            let fields = broker.as_object_mut().expect("broker profile");
            fields.remove("startup_override");
            for field in LOCAL_BROKER_FIELDS {
                fields.remove(field);
            }
        }
        PreferenceStore::write_json(
            path,
            &SettingsExport {
                format: FORMAT.into(),
                version: VERSION,
                settings,
            },
        )
    }

    /// Build a complete candidate before the caller persists it or changes any live sessions.
    pub fn import_settings(&self, path: &Path) -> Result<Preferences> {
        let invalid = tr("This is not a supported MQTT Monitor settings export.");
        let file = fs::File::open(path)?;
        ensure!(file.metadata()?.is_file(), invalid);
        let export: SettingsExport =
            serde_json::from_reader(io::BufReader::new(file)).context(invalid)?;
        ensure!(
            export.format == FORMAT && export.version == VERSION,
            invalid
        );
        let profiles = export.settings["brokers"].as_array().context(invalid)?;
        ensure!(!profiles.is_empty(), invalid);
        for profile in profiles {
            let fields = profile.as_object().context(invalid)?;
            ensure!(
                !LOCAL_BROKER_FIELDS
                    .iter()
                    .any(|field| fields.contains_key(*field)),
                tr("The export contains passwords or local TLS files.")
            );
            // Never match a local profile on a defaulted identity field.
            ensure!(
                ["name", "host", "port", "username", "tls", "verify_server"]
                    .iter()
                    .all(|field| fields.contains_key(*field)),
                invalid
            );
        }
        let mut result: Preferences = serde_json::from_value(export.settings).context(invalid)?;
        result.normalize();
        for (index, broker) in result.brokers.iter().enumerate() {
            ensure!(!broker.name.trim().is_empty(), tr("Enter a broker name."));
            result.validate_broker(broker, Some(index))?;
        }

        // Preserve local indices so the active session and the startup policy
        // cannot point at a newly imported broker.
        let incoming = std::mem::replace(&mut result.brokers, self.brokers.clone());
        result.active = self.active;
        result.connected_brokers.clone_from(&self.connected_brokers);
        result.startup_connection = self.startup_connection;
        result.check_updates = self.check_updates;
        result.beta_updates = self.beta_updates;
        result.normalize();
        let mut charts = std::mem::replace(&mut result.charts, self.charts.clone());
        for mut broker in incoming {
            if let Some(cards) = charts.remove(&broker.name) {
                result.charts.insert(broker.name.clone(), cards);
            } else {
                result.charts.remove(&broker.name);
            }
            let Some(local) = result
                .brokers
                .iter_mut()
                .find(|b| b.name.eq_ignore_ascii_case(&broker.name))
            else {
                broker.startup_override = None;
                result.brokers.push(broker);
                continue;
            };
            let name = &broker.name;
            ensure!(
                local.name == broker.name
                    && local.host == broker.host
                    && local.port == broker.port
                    && local.username == broker.username
                    && local.tls == broker.tls
                    && local.verify_server == broker.verify_server,
                crate::i18n::localized!(
                    "A broker named {name} has different connection settings. Rename it before importing.",
                    "De broker {name} heeft andere verbindingsgegevens. Hernoem de broker voor het importeren."
                )
            );
            broker.startup_override = local.startup_override;
            broker.password = local.password.take();
            broker.password_ref = local.password_ref.take();
            broker.root_ca = local.root_ca.take();
            broker.client_certificate = local.client_certificate.take();
            broker.client_key = local.client_key.take();
            *local = broker;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn transfer_omits_local_secrets_and_keeps_profiles_and_startup_policy() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("export.json");
        let mut source = Preferences::default();
        source.brokers[0].startup_override = Some(StartupConnection::Connect);
        source.brokers[0].password = Some(FilePassword("secret".into()));
        source.brokers[0].client_key = Some("private.pem".into());
        source.brokers[0].client_certificate = Some("client.pem".into());
        source.brokers[0].root_ca = Some("ca.pem".into());
        source.brokers[0].variables.insert("id".into(), "42".into());
        source.brokers.push(Broker {
            name: "Remote".into(),
            password_ref: Some("keychain".into()),
            ..Default::default()
        });
        source
            .charts
            .insert("Remote".into(), vec![ChartSource::default()]);
        source.shortcuts.push(PublishDraft::default());
        source.variables.insert("room".into(), "kitchen".into());
        source.rate_samples = 255;
        source.export_settings(&path).unwrap();
        let body = fs::read_to_string(&path).unwrap();
        assert!(!body.contains("startup_override"));
        for field in LOCAL_BROKER_FIELDS {
            assert!(!body.contains(field));
        }
        assert!(!body.contains("secret") && !body.contains(".pem") && !body.contains("keychain"));

        let mut local = Preferences::default();
        local.brokers[0].password = Some(FilePassword("local".into()));
        local.brokers[0].startup_override = Some(StartupConnection::Disconnected);
        local.brokers[0].client_key = Some("local.pem".into());
        local.brokers.insert(
            0,
            Broker {
                name: "Existing".into(),
                ..Default::default()
            },
        );
        local
            .charts
            .insert("Existing".into(), vec![ChartSource::default()]);
        local.active = 1;
        local.startup_connection = StartupConnection::Last;
        local.connected_brokers = vec![1];
        local.check_updates = false;
        local.beta_updates = true;
        let result = local.import_settings(&path).unwrap();
        assert_eq!(result.brokers.len(), 3);
        assert_eq!(result.brokers[0], local.brokers[0]);
        assert_eq!(result.active, 1);
        assert_eq!(
            result.broker().startup_override,
            local.broker().startup_override
        );
        assert_eq!(result.broker().password, local.broker().password);
        assert_eq!(result.broker().client_key, local.broker().client_key);
        assert_eq!(result.broker().variables["id"], "42");
        assert!(result.brokers[2].password_ref.is_none());
        assert_eq!(result.charts.len(), 2);
        assert_eq!(result.shortcuts, source.shortcuts);
        assert_eq!(result.variables, source.variables);
        assert!(result.startup_connection == StartupConnection::Last);
        assert_eq!(result.connected_brokers, [1]);
        assert!(!result.check_updates && result.beta_updates);
        assert_eq!(result.rate_samples, 50);
    }

    #[test]
    fn invalid_or_conflicting_exports_are_rejected_before_applying_anything() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("export.json");
        let local = Preferences::default();
        local.export_settings(&path).unwrap();
        let file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let reject = |value: &Value| {
            fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
            assert!(local.import_settings(&path).is_err());
        };
        reject(&file["settings"]);
        let mut invalid = file.clone();
        invalid["version"] = json!(999);
        reject(&invalid);
        for field in LOCAL_BROKER_FIELDS {
            let mut invalid = file.clone();
            invalid["settings"]["brokers"][0][field] = json!("local-file");
            reject(&invalid);
        }
        for (field, value) in [
            ("host", json!("other")),
            ("port", json!(1883)),
            ("username", json!("user")),
            ("tls", json!(true)),
            ("verify_server", json!(false)),
        ] {
            let mut invalid = file.clone();
            invalid["settings"]["brokers"][0][field] = value;
            reject(&invalid);
        }
        let mut duplicate = file.clone();
        duplicate["settings"]["brokers"]
            .as_array_mut()
            .unwrap()
            .push(file["settings"]["brokers"][0].clone());
        reject(&duplicate);
    }
}

use knus::Decode;
use schemars::JsonSchema;
use serde::Deserialize;

/// Layout session persistence.
///
/// When enabled, the backend keeps a JSONC snapshot of the Niri layout under
/// `$XDG_STATE_HOME/way-edges/` and restores it on startup. The feature is
/// opt-in so it never changes the behavior of existing configurations.
#[derive(Debug, Clone, PartialEq, Decode, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case", default)]
#[schemars(deny_unknown_fields)]
pub struct SessionConfig {
    #[knus(child, default = dt_session_enabled(), unwrap(argument))]
    #[serde(default = "dt_session_enabled")]
    pub enabled: bool,

    #[knus(child, default = dt_session_restore_on_startup(), unwrap(argument))]
    #[serde(default = "dt_session_restore_on_startup")]
    pub restore_on_startup: bool,

    #[knus(child, default = dt_session_auto_save(), unwrap(argument))]
    #[serde(default = "dt_session_auto_save")]
    pub auto_save: bool,

    #[knus(child, default = dt_session_save_delay_ms(), unwrap(argument))]
    #[serde(default = "dt_session_save_delay_ms")]
    pub save_delay_ms: u64,

    #[knus(child, default = dt_session_restore_timeout_ms(), unwrap(argument))]
    #[serde(default = "dt_session_restore_timeout_ms")]
    pub restore_timeout_ms: u64,

    #[knus(child, default = dt_session_launch_missing(), unwrap(argument))]
    #[serde(default = "dt_session_launch_missing")]
    pub launch_missing: bool,

    #[knus(child, default = dt_session_include_floating(), unwrap(argument))]
    #[serde(default = "dt_session_include_floating")]
    pub include_floating: bool,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub state_file: Option<String>,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            enabled: dt_session_enabled(),
            restore_on_startup: dt_session_restore_on_startup(),
            auto_save: dt_session_auto_save(),
            save_delay_ms: dt_session_save_delay_ms(),
            restore_timeout_ms: dt_session_restore_timeout_ms(),
            launch_missing: dt_session_launch_missing(),
            include_floating: dt_session_include_floating(),
            state_file: None,
        }
    }
}

macro_rules! def_fallback {
    ($func_name:ident, $ret_type:ty, $value:expr) => {
        pub fn $func_name() -> $ret_type {
            $value
        }
    };
}

def_fallback!(dt_session_enabled, bool, false);
def_fallback!(dt_session_restore_on_startup, bool, true);
def_fallback!(dt_session_auto_save, bool, false);
def_fallback!(dt_session_save_delay_ms, u64, 800);
def_fallback!(dt_session_restore_timeout_ms, u64, 20_000);
def_fallback!(dt_session_launch_missing, bool, true);
def_fallback!(dt_session_include_floating, bool, true);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::def::{parse_jsonc, parse_kdl};

    #[test]
    fn defaults_are_conservative() {
        let config = SessionConfig::default();
        assert!(!config.enabled);
        assert!(config.restore_on_startup);
        assert!(!config.auto_save);
        assert_eq!(config.save_delay_ms, 800);
        assert_eq!(config.restore_timeout_ms, 20_000);
        assert!(config.launch_missing);
        assert!(config.include_floating);
        assert_eq!(config.state_file, None);
    }

    #[test]
    fn decodes_from_kdl_and_json() {
        let kdl = parse_kdl(
            r##"session {
                enabled true
                restore-on-startup false
                auto-save true
                save-delay-ms 1200
                restore-timeout-ms 5000
                launch-missing true
                include-floating false
                state-file "/tmp/session.jsonc"
            }"##,
        )
        .unwrap();
        let json = parse_jsonc(
            r##"{
                "session": {
                    "enabled": true,
                    "restore-on-startup": false,
                    "auto-save": true,
                    "save-delay-ms": 1200,
                    "restore-timeout-ms": 5000,
                    "launch-missing": true,
                    "include-floating": false,
                    "state-file": "/tmp/session.jsonc"
                },
                "widgets": []
            }"##,
        )
        .unwrap();
        for root in [kdl, json] {
            assert_eq!(
                root.session,
                SessionConfig {
                    enabled: true,
                    restore_on_startup: false,
                    auto_save: true,
                    save_delay_ms: 1200,
                    restore_timeout_ms: 5000,
                    launch_missing: true,
                    include_floating: false,
                    state_file: Some("/tmp/session.jsonc".into()),
                }
            );
        }
    }

    #[test]
    fn missing_session_uses_defaults() {
        let root = parse_jsonc(r#"{"widgets": []}"#).unwrap();
        assert_eq!(root.session, SessionConfig::default());
        let root = parse_kdl("").unwrap();
        assert_eq!(root.session, SessionConfig::default());
    }
}

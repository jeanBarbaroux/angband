use angband_core::config::*;
use angband_core::legacy::import_legacy;

const JEAN: &str = include_str!("fixtures/save-jean.json");

fn device(cfg: &Config) -> &DeviceConfig {
    cfg.devices.get("TESTSERIAL01").expect("appareil importé")
}

#[test]
fn imports_jean_profiles() {
    let (cfg, _) = import_legacy(JEAN).unwrap();
    let d = device(&cfg);
    let names: Vec<_> = d.profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["profile1", "Salon", "Chambre"]);
    assert_eq!(d.current_profile, "profile1");
    assert_eq!(d.display_name, "pcpanel1");
}

#[test]
fn profile1_actions() {
    let (cfg, _) = import_legacy(JEAN).unwrap();
    let p = device(&cfg).profile("profile1").unwrap();
    assert_eq!(p.analog[5], Some(AnalogAction::FocusVolume));
    assert_eq!(
        p.analog[6],
        Some(AnalogAction::AppVolume {
            apps: vec!["firefox.exe".into()],
            device: None
        })
    );
    assert_eq!(p.analog[3], Some(AnalogAction::DeviceVolume { device: None }));
    assert_eq!(p.analog[2], None);
    assert_eq!(p.analog[0], None);
    assert_eq!(p.buttons[0], Some(ButtonAction::Profile { name: "Salon".into() }));
    assert_eq!(p.buttons[2], Some(ButtonAction::Media { key: MediaKey::Prev }));
    assert_eq!(
        p.buttons[3],
        Some(ButtonAction::Media {
            key: MediaKey::PlayPause
        })
    );
    assert_eq!(p.buttons[4], Some(ButtonAction::Media { key: MediaKey::Next }));
    assert!(p.controls[5].logarithmic);
    assert!(!p.controls[0].logarithmic);
    assert_eq!(p.controls[0].button_debounce_ms, 50);
    assert_eq!(p.controls[0].max_trim, 100);
}

#[test]
fn salon_shortcuts_and_lighting() {
    let (cfg, _) = import_legacy(JEAN).unwrap();
    let p = device(&cfg).profile("Salon").unwrap();
    assert_eq!(
        p.buttons[2],
        Some(ButtonAction::Run {
            command: r"wscript.exe C:\Users\user\GoveeControl\govee.vbs scene-".into()
        })
    );
    assert_eq!(
        p.analog[5],
        Some(AnalogAction::AppVolume {
            apps: vec!["Govee-ordinateur.exe".into()],
            device: None
        })
    );
    let orange = Rgb(0xff, 0x80, 0x00);
    assert_eq!(p.lighting.mode, LightingMode::Custom);
    assert_eq!(
        p.lighting.sliders[0],
        SliderLight::VolumeGradient {
            from: orange,
            to: orange
        }
    );
    assert_eq!(p.lighting.logo, LogoLight::Static { color: orange });
    assert_eq!(
        p.lighting.knobs[3],
        KnobLight::VolumeGradient {
            from: Rgb(0, 0, 0),
            to: Rgb(255, 255, 255)
        }
    );
    assert_eq!(p.lighting.knobs[0], KnobLight::Static { color: Rgb(0, 0, 0) });
}

#[test]
fn settings_imported() {
    let (cfg, _) = import_legacy(JEAN).unwrap();
    assert_eq!(cfg.settings.obs.port, 4455);
    assert!(!cfg.settings.obs.enabled);
    assert_eq!(cfg.settings.obs.address, "localhost");
    assert_eq!(cfg.settings.voicemeeter.path, r"C:\Program Files (x86)\VB\Voicemeeter");
}

#[test]
fn tolerates_odd_entries() {
    let json = r#"{"devices":{"S1":{"displayName":"x","currentProfile":"p","profiles":[
        {"name":"p","dialData":[["weird"],[],null],"buttonData":[null,["profile",null]],
         "lightingConfig":{"lightingMode":"CUSTOM","logoConfig":{"mode":"STATIC","color":"pas une couleur"}}}
    ]}}}"#;
    let (cfg, warnings) = import_legacy(json).unwrap();
    let p = cfg.devices["S1"].profile("p").unwrap();
    assert!(p.analog.iter().all(Option::is_none));
    assert!(p.buttons.iter().all(Option::is_none));
    assert_eq!(p.controls[8], ControlSettings::default());
    assert_eq!(p.lighting.logo, LogoLight::Static { color: Rgb::BLACK });
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].message.contains("weird"));
    assert!(warnings[1].message.contains("profile sans paramètres"));
}

#[test]
fn unnamed_profiles_are_numbered() {
    let json = r#"{"devices":{"S":{"displayName":"x","currentProfile":"","profiles":[
        {},{"name":"profil 2"},{"name":""},{"name":"Salon"}]}}}"#;
    let (cfg, _) = import_legacy(json).unwrap();
    let names: Vec<_> = cfg.devices["S"].profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["profil 1", "profil 2", "profil 3", "Salon"]);
}

fn one(entry: &str, as_dial: bool) -> (Option<AnalogAction>, Option<ButtonAction>) {
    let field = if as_dial { "dialData" } else { "buttonData" };
    let json = format!(
        r#"{{"devices":{{"S":{{"displayName":"x","currentProfile":"p","profiles":[{{"name":"p","{field}":[{entry}]}}]}}}}}}"#
    );
    let (cfg, _) = import_legacy(&json).unwrap();
    let p = cfg.devices["S"].profile("p").unwrap().clone();
    (p.analog[0].clone(), p.buttons[0].clone())
}

#[test]
fn every_legacy_type_maps() {
    use AnalogAction as A;
    use ButtonAction as B;
    let dial = |e: &str| one(e, true).0;
    let btn = |e: &str| one(e, false).1;

    assert_eq!(
        dial(r#"["app_volume","a.exe","b.exe","dev1"]"#),
        Some(A::AppVolume {
            apps: vec!["a.exe".into(), "b.exe".into()],
            device: Some("dev1".into())
        })
    );
    assert_eq!(dial(r#"["focus_volume"]"#), Some(A::FocusVolume));
    assert_eq!(
        dial(r#"["device_volume","dev2"]"#),
        Some(A::DeviceVolume {
            device: Some("dev2".into())
        })
    );
    assert_eq!(
        dial(r#"["obs_dial",null,"Mic"]"#),
        Some(A::ObsSourceVolume { source: "Mic".into() })
    );
    assert_eq!(
        dial(r#"["voicemeeter_dial","basic","STRIP","1","GAIN"]"#),
        Some(A::Voicemeeter(VoicemeeterDial {
            mode: VmMode::Basic,
            raw: vec![Some("STRIP".into()), Some("1".into()), Some("GAIN".into())]
        }))
    );
    assert_eq!(
        btn(r#"["keystroke","ctrl+shift+a"]"#),
        Some(B::Keystroke {
            keys: "ctrl+shift+a".into()
        })
    );
    assert_eq!(btn(r#"["keystroke",""]"#), None);
    assert_eq!(
        btn(r#"["shortcut","C:\\a.exe"]"#),
        Some(B::Run {
            command: r"C:\a.exe".into()
        })
    );
    assert_eq!(btn(r#"["media","media2"]"#), Some(B::Media { key: MediaKey::Stop }));
    assert_eq!(btn(r#"["media","media5"]"#), Some(B::Media { key: MediaKey::Mute }));
    assert_eq!(
        btn(r#"["end_program","specific","x.exe"]"#),
        Some(B::EndProgram {
            target: EndTarget::Named("x.exe".into())
        })
    );
    assert_eq!(
        btn(r#"["end_program","focused"]"#),
        Some(B::EndProgram {
            target: EndTarget::Focused
        })
    );
    assert_eq!(
        btn(r#"["sound_device","d1"]"#),
        Some(B::SetDefaultDevice { device: "d1".into() })
    );
    assert_eq!(
        btn(r#"["toggle_device","d1|d2"]"#),
        Some(B::ToggleDefaultDevice {
            devices: vec!["d1".into(), "d2".into()]
        })
    );
    assert_eq!(
        btn(r#"["mute_app","x.exe","MUTE"]"#),
        Some(B::MuteApp {
            app: "x.exe".into(),
            mode: MuteMode::Mute
        })
    );
    assert_eq!(
        btn(r#"["mute_device","","toggle"]"#),
        Some(B::MuteDevice {
            device: None,
            mode: MuteMode::Toggle
        })
    );
    assert_eq!(
        btn(r#"["obs_button","set_scene","Jeu"]"#),
        Some(B::ObsSetScene { scene: "Jeu".into() })
    );
    assert_eq!(
        btn(r#"["obs_button","mute_source","Mic","unmute"]"#),
        Some(B::ObsMuteSource {
            source: "Mic".into(),
            mode: MuteMode::Unmute
        })
    );
    assert_eq!(
        btn(r#"["voicemeeter_button","advanced","Strip[0].Mute","TOGGLE"]"#),
        Some(B::Voicemeeter(VoicemeeterButton {
            mode: VmMode::Advanced,
            raw: vec![Some("Strip[0].Mute".into()), Some("TOGGLE".into())]
        }))
    );
    assert_eq!(btn(r#"["profile","Salon"]"#), Some(B::Profile { name: "Salon".into() }));
}

#[test]
fn lighting_global_modes() {
    let json = r##"{"devices":{"S":{"displayName":"x","currentProfile":"p","profiles":[{"name":"p",
        "lightingConfig":{"lightingMode":"ALL_WAVE","allColor":"#102030","waveHue":10,"waveBrightness":200,
        "waveSpeed":5,"waveReverse":1,"waveBounce":0,"rainbowVertical":1,
        "logoConfig":{"mode":"BREATH","hue":7,"brightness":100,"speed":3}}}]}}}"##;
    let (cfg, _) = import_legacy(json).unwrap();
    let l = &cfg.devices["S"].profile("p").unwrap().lighting;
    assert_eq!(l.mode, LightingMode::AllWave);
    assert_eq!(l.all_color, Rgb(0x10, 0x20, 0x30));
    assert_eq!(
        l.wave,
        Wave {
            hue: 10,
            brightness: 200,
            speed: 5,
            reverse: true,
            bounce: false
        }
    );
    assert!(l.rainbow.vertical);
    assert_eq!(
        l.logo,
        LogoLight::Breath {
            hue: 7,
            brightness: 100,
            speed: 3
        }
    );
}

#[test]
fn incomplete_end_program_is_no_action() {
    assert_eq!(one(r#"["end_program","specific",""]"#, false).1, None);
    assert_eq!(one(r#"["end_program","specific",null]"#, false).1, None);
    assert_eq!(one(r#"["end_program"]"#, false).1, None);
    let json = r#"{"devices":{"S":{"displayName":"x","currentProfile":"p","profiles":[{"name":"p",
        "buttonData":[["end_program","specific",""]]}]}}}"#;
    let (_, warnings) = import_legacy(json).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
}

#[test]
fn dangling_current_profile_falls_back_to_first() {
    let json =
        r#"{"devices":{"S":{"displayName":"x","currentProfile":"disparu","profiles":[{"name":"a"},{"name":"b"}]}}}"#;
    let (cfg, _) = import_legacy(json).unwrap();
    assert_eq!(cfg.devices["S"].current_profile, "a");
}

#[test]
fn device_without_profiles_gets_one() {
    let json = r#"{"devices":{"S":{"displayName":"x","currentProfile":"p","profiles":[]}}}"#;
    let (cfg, _) = import_legacy(json).unwrap();
    assert_eq!(cfg.devices["S"].profiles.len(), 1);
    assert!(cfg.devices["S"].current().is_some());
}

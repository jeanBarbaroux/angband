# Angband — Plan 1 : le cœur (PCPanel Pro, son, profils, éclairage, import)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Une appli Windows dans la zone de notification qui remplace le logiciel PCPanel officiel pour la PCPanel Pro : elle importe `save.json` et exécute toutes les actions son / boutons / profils / éclairage de l'officiel 2.2.

**Architecture:** Workspace Cargo. Logique pure et testable dans `angband-core` (config, import, calculs, moteur) et `angband-hid` (encodage/décodage du protocole) ; tout ce qui touche Windows dans `angband-win` derrière le trait `Backend` du cœur ; l'appli Tauri 2 (`app/`) ne fait que câbler, sans fenêtre dans ce plan.

**Tech Stack:** Rust stable (MSVC), Tauri 2 (tray, `tauri-plugin-autostart`, `tauri-plugin-dialog`), `hidapi`, `windows` (WASAPI, SendInput, processus), `serde`/`serde_json`, `tracing`, `crossbeam-channel`.

**Spec:** `docs/superpowers/specs/2026-12-22-angband-design.md`

**Découpage du projet** (un plan par partie, chacune utilisable seule) :
1. **Ce plan** — le cœur. À la fin, Angband remplace l'officiel ; les variateurs Govee actuels continuent de marcher (ce sont des `app_volume` et des `shortcut`).
2. Govee natif (+ import GoveeControl, règle « premier mouvement »).
3. Fenêtre de réglages (Tauri, schéma de la Pro).
4. Volume par site (extension Firefox + pont local).
5. OBS et Voicemeeter (exécution réelle ; ce plan les importe et les stocke seulement).

## Global Constraints

- Matériel : PCPanel Pro, HID **VID `0x0483`, PID `0xA3C5`**, paquets de **64 octets** (écriture : octet de report `0x00` + 64 octets), lecture avec timeout 100 ms.
- 9 commandes analogiques : index 0–4 = molettes, 5–8 = sliders. 5 boutons : index 0–4 = clic des molettes.
- Valeurs analogiques brutes 0–255.
- Windows 11, aucun droit administrateur à l'exécution.
- L'import **lit** `%LOCALAPPDATA%\PCPanel Software\save.json`, ne l'écrit jamais. Config Angband : `%APPDATA%\Angband\config.json`.
- Latence slider → volume < 30 ms ; ~0 % CPU au repos.
- Audio : la position physique s'applique immédiatement au lancement et au changement de profil.
- Licence GPL-3.0. Aucun code copié depuis `nvdweem/PCPanel` ou `pcpanel-revive` (lecture pour le protocole uniquement).
- README : mention « Projet indépendant, non affilié à PCPanel / getpcpanel.com. »
- Commits au nom de Jean (config git existante), se terminant par `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Repo public : aucune donnée personnelle dans les fixtures (chemins `C:\Users\jbarb` → `C:\Users\user`, numéro de série remplacé par `TESTSERIAL01`).

## Review Focus

1. **PCPanel débranchée/rebranchée ou PC sorti de veille** : Angband la retrouve seul (scan toutes les 2 s), renvoie init + éclairage, sans redémarrage. → test `device::tests::reconnect_state_machine` (Task 6).
2. **Appli cible absente puis lancée plus tard** (Spotify fermé au démarrage) : pas d'erreur en boucle ; le slider agit dès que l'appli joue. Les sessions audio sont résolues à chaque application de volume, jamais mises en cache. → test `engine::tests::missing_target_is_silent_and_retried` (Task 7) + vérif manuelle Task 10.
3. **Slider bougé très vite** : pas de retard qui s'accumule ; seule la dernière valeur par commande est appliquée quand la file déborde. → test `engine::tests::coalesces_analog_bursts` (Task 7).
4. **`save.json` avec entrées bizarres** (tableaux de `null`, chaînes vides, type inconnu, profil manquant, champs absents) : l'import réussit, l'entrée devient « aucune action » et est journalisée. → test `legacy::tests::tolerates_odd_entries` (Task 3).
5. **Bouton « profil » vers un nom inexistant** (profil renommé) : rien ne se passe, journalisé, pas de panique. → test `engine::tests::unknown_profile_is_ignored` (Task 7).

---

### Task 0: Outils de compilation

**Files:** aucun.

- [ ] **Step 1: Installer rustup et la toolchain MSVC**

Run: `winget install --id Rustlang.Rustup -e --accept-source-agreements --accept-package-agreements` puis `winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"` (demande une validation UAC à Jean : le prévenir).

- [ ] **Step 2: Vérifier**

Run (nouveau shell) : `rustc --version; cargo --version; cargo install tauri-cli --version "^2" --locked; cargo tauri --version`
Expected : versions affichées, `tauri-cli 2.x`.

---

### Task 1: Workspace, repo GitHub, CI

**Files:**
- Create: `Cargo.toml` (workspace : `crates/angband-core`, `crates/angband-hid`, `crates/angband-win`, `app`)
- Create: `crates/*/Cargo.toml`, `crates/*/src/lib.rs`, `app/` (crate `angband-app`) (via `cargo tauri init`, sans fenêtre : `app.windows = []` dans `tauri.conf.json`, identifier `app.angband.desktop`)
- Create: `README.md`, `LICENSE` (GPL-3.0 texte officiel), `.gitignore` (`target/`, `node_modules/`), `rustfmt.toml` (`max_width = 120`)
- Create: `.github/workflows/ci.yml`
- Modify: `docs/superpowers/specs/2026-12-22-angband-design.md` (retirer le numéro de série)

- [ ] **Step 1: Créer le workspace et un test fumée** `angband_core::version() -> &'static str` renvoyant `env!("CARGO_PKG_VERSION")`, test `version_is_set` (`assert!(!version().is_empty())`).
- [ ] **Step 2: Vérifier** — Run: `cargo test --workspace` → PASS ; `cargo clippy --workspace -- -D warnings` → aucun avertissement.
- [ ] **Step 3: CI** — `ci.yml` sur `windows-latest`, push + PR : `cargo fmt --check`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`.
- [ ] **Step 4: README** — en français : ce que c'est, statut (« en développement »), la mention de non-affiliation, licence.
- [ ] **Step 5: Commit et création du repo**

```bash
git add -A && git commit -m "chore: workspace Rust, CI, licence"
gh repo create jeanBarbaroux/angband --public --source . --push --description "Logiciel libre en Rust pour la PCPanel Pro (remplace le logiciel officiel)"
```
Expected : URL du repo affichée ; l'onglet Actions montre la CI verte (`gh run watch`).

---

### Task 2: Modèle de config et persistance

**Files:**
- Create: `crates/angband-core/src/config.rs`, `crates/angband-core/src/config/store.rs`

**Interfaces — Produces:**
```rust
pub struct Config { pub version: u32 /* = 1 */, pub devices: BTreeMap<String /*serial*/, DeviceConfig>, pub settings: Settings }
pub struct Settings { pub obs: ObsSettings { enabled, address, port: u16, password: Option<String> }, pub voicemeeter: VoicemeeterSettings { enabled, path }, pub official_autostart_backup: Option<String> }
pub struct DeviceConfig { pub display_name: String, pub profiles: Vec<Profile>, pub current_profile: String }
pub struct Profile { pub name: String, pub analog: [Option<AnalogAction>; 9], pub buttons: [Option<ButtonAction>; 5], pub controls: [ControlSettings; 9], pub lighting: Lighting }
pub struct ControlSettings { pub min_trim: u8 /*0*/, pub max_trim: u8 /*100*/, pub logarithmic: bool, pub button_debounce_ms: u16 /*50*/ }
pub enum AnalogAction { AppVolume { apps: Vec<String>, device: Option<String> }, FocusVolume, DeviceVolume { device: Option<String> }, ObsSourceVolume { source: String }, Voicemeeter(VoicemeeterDial) }
pub enum ButtonAction { Keystroke { keys: String }, Run { command: String }, Media(MediaKey), EndProgram(EndTarget), SetDefaultDevice { device: String }, ToggleDefaultDevice { devices: Vec<String> }, MuteApp { app: String, mode: MuteMode }, MuteDevice { device: Option<String>, mode: MuteMode }, ObsSetScene { scene: String }, ObsMuteSource { source: String, mode: MuteMode }, Voicemeeter(VoicemeeterButton), Profile { name: String } }
pub enum MediaKey { PlayPause, Stop, Prev, Next, Mute }
pub enum MuteMode { Toggle, Mute, Unmute }
pub enum EndTarget { Focused, Named(String) }
pub struct VoicemeeterDial { pub mode: VmMode /*Basic|Advanced*/, pub raw: Vec<Option<String>> }   // stocké tel quel, exécuté au plan 5
pub struct VoicemeeterButton { pub mode: VmMode, pub raw: Vec<Option<String>> }
pub struct Lighting { pub mode: LightingMode, pub all_color: Rgb, pub rainbow: Rainbow { phase_shift: u8, brightness: u8, speed: u8, reverse: bool, vertical: bool }, pub wave: Wave { hue: u8, brightness: u8, speed: u8, reverse: bool, bounce: bool }, pub breath: Breath { hue: u8, brightness: u8, speed: u8 }, pub knobs: [KnobLight; 5], pub slider_labels: [Rgb; 4], pub sliders: [SliderLight; 4], pub logo: LogoLight }
pub enum LightingMode { Custom, AllColor, AllRainbow, AllWave, AllBreath }
pub enum KnobLight { Static(Rgb), VolumeGradient(Rgb, Rgb) }
pub enum SliderLight { Static(Rgb), VolumeGradient(Rgb, Rgb) }
pub enum LogoLight { Static(Rgb), Rainbow { brightness: u8, speed: u8 }, Breath { hue: u8, brightness: u8, speed: u8 } }
pub struct Rgb(pub u8, pub u8, pub u8);  // serde : "#rrggbb"
impl DeviceConfig { pub fn profile(&self, name: &str) -> Option<&Profile>; pub fn current(&self) -> Option<&Profile> }
// store.rs
pub fn config_path() -> PathBuf;                       // %APPDATA%\Angband\config.json
pub fn load(path: &Path) -> Result<Option<Config>, ConfigError>;   // Ok(None) si absent
pub fn save(path: &Path, cfg: &Config) -> Result<(), ConfigError>; // écriture atomique : .tmp puis rename
```
Tous les types : `Serialize, Deserialize, Clone, Debug, PartialEq`, `#[serde(rename_all = "camelCase")]`, enums en `#[serde(tag = "type")]`. Erreurs : `thiserror`.

- [ ] **Step 1: Tests** dans `store.rs` : `roundtrip_preserves_config` (save puis load dans un `tempfile::TempDir` → égal), `missing_file_is_none`, `save_is_atomic` (après save, aucun `config.json.tmp` restant), `rgb_serializes_as_hex` (`Rgb(255,128,0)` ↔ `"#ff8000"`, parse aussi `"#FF8000"`).
- [ ] **Step 2:** `cargo test -p angband-core config` → FAIL (types absents).
- [ ] **Step 3:** Implémenter les types et `store.rs`.
- [ ] **Step 4:** `cargo test -p angband-core config` → PASS.
- [ ] **Step 5:** Commit `feat(core): modèle de config et persistance`.

---

### Task 3: Import de `save.json` (format officiel 2.2)

**Files:**
- Create: `crates/angband-core/src/legacy.rs`
- Create: `crates/angband-core/tests/fixtures/save-jean.json` (copie de `%LOCALAPPDATA%\PCPanel Software\save.json`, anonymisée selon les contraintes globales)
- Test: `crates/angband-core/tests/legacy_import.rs`

**Interfaces:**
- Consumes: types de Task 2.
- Produces: `pub fn legacy_save_path() -> PathBuf` ; `pub fn import_legacy(json: &str) -> Result<(Config, Vec<ImportWarning>), LegacyError>` ; `pub struct ImportWarning { pub profile: String, pub control: String, pub message: String }`.

Format source : `devices.<serial>.{displayName, currentProfile, profiles[]}` ; profil : `name`, `dialData` (9 tableaux de 10 chaînes/nulls), `buttonData` (5), `knobSettings` (9 × `{minTrim,maxTrim,logarithmic,buttonDebounce}`), `lightingConfig`. Racine : `obsEnabled`, `obsAddress`, `obsPort` (chaîne), `obsPassword`, `voicemeeterEnabled`, `voicemeeterPath`. Les champs `dialData`/`buttonData`… à la racine de l'appareil (copie du profil courant) sont ignorés.

Correspondance (d = tableau, chaîne vide ⇒ absent) :

| source | cible |
|---|---|
| `app_volume` d1,d2 apps, d3 device | `AppVolume { apps: [d1,d2] non vides, device }` ; aucune app ⇒ `None` (pas d'avertissement) |
| `focus_volume` | `FocusVolume` |
| `device_volume` d1 | `DeviceVolume { device: d1 ou None = défaut }` |
| `obs_dial` d2 | `ObsSourceVolume { source: d2 }` |
| `voicemeeter_dial` d1=`basic`/`advanced` | `Voicemeeter(VoicemeeterDial { mode, raw: d[2..] })` |
| `keystroke` d1 | `Keystroke { keys }` (vide ⇒ None) |
| `shortcut` d1 | `Run { command }` |
| `media` d1 | `media1`→PlayPause, `media2`→Stop, `media3`→Prev, `media4`→Next, `media5`→Mute |
| `end_program` d1=`specific` | `EndProgram(Named(d2))`, sinon `Focused` |
| `sound_device` d1 | `SetDefaultDevice` |
| `toggle_device` d1 | `ToggleDefaultDevice { devices: d1.split('|') }` |
| `mute_app` d1, d2 | `MuteApp { app, mode }` (`toggle`/`mute`/`unmute`, insensible à la casse ; inconnu ⇒ Toggle) |
| `mute_device` d1, d2 | `MuteDevice { device, mode }` |
| `obs_button` d1=`set_scene` d2 / `mute_source` d2,d3 | `ObsSetScene` / `ObsMuteSource` |
| `voicemeeter_button` | `Voicemeeter(VoicemeeterButton { mode, raw: d[2..] })` |
| `profile` d1 | `Profile { name }` |
| autre type | `None` + `ImportWarning` |

Éclairage : `lightingMode` `CUSTOM`/`ALL_COLOR`/`ALL_RAINBOW`/`ALL_WAVE`/`ALL_BREATH` (inconnu ⇒ Custom) ; `allColor` ; `rainbow*`, `wave*`, `breath*` (entiers 0–255, booléens = `!= 0`) ; `knobConfigs[i].mode` `STATIC`→Static(color1), `VOLUME_GRADIENT`→VolumeGradient(color1,color2) ; `sliderLabelConfigs[i].color` ; `sliderConfigs[i]` idem knobs ; `logoConfig.mode` `STATIC`(color)/`RAINBOW`(brightness,speed)/`BREATH`(hue,brightness,speed). Couleur absente ou invalide ⇒ `#000000`. Tableaux trop courts ⇒ complétés par défaut.

- [ ] **Step 1: Tests** (`tests/legacy_import.rs`) :
  - `imports_jean_profiles` : 3 profils `["profile1","Salon","Chambre"]`, `current_profile == "profile1"`.
  - `profile1_actions` : analog[5] == `FocusVolume` ; analog[6] == `AppVolume{apps:["firefox.exe"],device:None}` ; analog[3] == `DeviceVolume{device:None}` ; analog[2] == `None` ; buttons[0] == `Profile{name:"Salon"}` ; buttons[2] == `Media(Prev)`, [3] == `Media(PlayPause)`, [4] == `Media(Next)` ; `controls[5].logarithmic == true`, `controls[0].logarithmic == false`, `button_debounce_ms == 50`.
  - `salon_shortcuts_and_lighting` : Salon buttons[2] == `Run{command:"wscript.exe C:\\Users\\user\\GoveeControl\\govee.vbs scene-"}` ; analog[5] == `AppVolume{apps:["Govee-ordinateur.exe"],..}` ; lighting.sliders[0] == `VolumeGradient(#ff8000,#ff8000)` ; logo == `Static(#ff8000)` ; knobs[3] == `VolumeGradient(#000000,#ffffff)`.
  - `settings_imported` : obs.port == 4455, obs.enabled == false, voicemeeter.path == `C:\Program Files (x86)\VB\Voicemeeter`.
  - `tolerates_odd_entries` (Review Focus 4) : JSON construit à la main avec `dialData` de 3 entrées dont `["weird"]`, `[]`, `null` ; `knobSettings` absent ; `lightingConfig` absent ; `logoConfig.color = "pas une couleur"` → `Ok`, une `ImportWarning` pour `weird`, valeurs par défaut ailleurs.
  - `every_legacy_type_maps` : un `buttonData`/`dialData` par type du tableau ci-dessus → variante attendue.
- [ ] **Step 2:** `cargo test -p angband-core --test legacy_import` → FAIL.
- [ ] **Step 3:** Implémenter `import_legacy` (désérialiser en `serde_json::Value`, pas de structs strictes, pour la tolérance).
- [ ] **Step 4:** `cargo test -p angband-core --test legacy_import` → PASS.
- [ ] **Step 5:** Commit `feat(core): import de la config PCPanel officielle`.

---

### Task 4: Calcul des commandes (courbe, bornes) et anti-rebond

**Files:**
- Create: `crates/angband-core/src/control.rs`

**Interfaces — Produces:**
- `pub fn analog_level(raw: u8, s: &ControlSettings) -> f32` — 0.0..=1.0.
- `pub struct Debouncer` ; `impl Debouncer { pub fn new() -> Self; pub fn accept(&mut self, button: usize, pressed: bool, now: Instant, window_ms: u16) -> bool }` — `true` si l'appui doit déclencher l'action.

Algorithme de `analog_level` (parité officielle) :
```
x = raw / 255
c = if logarithmic { (B^(100x) - 1) / (B^100 - 1) } else { x }   avec B = 1.04723275
level = min_trim/100 + c * (max_trim/100 - min_trim/100)
```
Anti-rebond : un appui (`pressed == true`) est accepté si aucun appui n'a été accepté sur ce bouton dans les `window_ms` précédentes (fenêtre bornée à 0..=200 ms) ; les relâchements renvoient toujours `false` (l'officiel 2.2 agit à l'appui).

- [ ] **Step 1: Tests** : `linear_endpoints` (0→0.0, 255→1.0), `linear_mid` (128 → 0.502 ±0.001), `log_mid` (128, log → 0.0914 ±0.002), `log_endpoints` (0→0, 255→1), `trims` (min 20 / max 80 : 0→0.2, 255→0.8), `debounce_rejects_bounce` (appui t=0 accepté, t=30 ms refusé avec fenêtre 50, t=60 ms accepté), `debounce_ignores_release`, `debounce_window_clamped` (fenêtre 1000 traitée comme 200).
- [ ] **Step 2:** `cargo test -p angband-core control` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** `cargo test -p angband-core control` → PASS.
- [ ] **Step 5:** Commit `feat(core): courbes, bornes et anti-rebond`.

---

### Task 5: Encodage de l'éclairage Pro

**Files:**
- Create: `crates/angband-core/src/lighting_pro.rs` (dans le cœur, car il dépend de `Lighting` ; `angband-hid` ne connaît que `Packet`)

**Interfaces:**
- Consumes: `Lighting` et types associés (Task 2).
- Produces: `pub fn encode_pro(l: &Lighting) -> Vec<Packet>` (`angband_core::lighting_pro`). `angband-hid` expose `pub type Packet = [u8; 64];` et `pub fn init_packet() -> Packet` (= `[0x01, 0, …]`), créés dans cette tâche dans `crates/angband-hid/src/lib.rs`.

Octets (zéros en fin de paquet ; couleurs brutes, sans mise à l'échelle) :
- `AllColor` → 1 paquet `05 04 02 r g b`
- `AllRainbow` → `05 04 (vertical ? 02 : 01) phase FF brightness speed reverse`
- `AllWave` → `05 04 03 hue FF brightness speed reverse bounce`
- `AllBreath` → `05 04 04 hue FF brightness speed`
- `Custom` → 4 paquets, dans cet ordre :
  1. molettes `05 02` + 5 emplacements de 7 octets : Static `01 r g b 00 00 00`, VolumeGradient `02 r1 g1 b1 r2 g2 b2`
  2. étiquettes `05 01` + 4 emplacements de 7 : `01 r g b 00 00 00`
  3. sliders `05 00` + 4 emplacements de 7 : Static `01 r g b r g b`, VolumeGradient `03 r1 g1 b1 r2 g2 b2`
  4. logo `05 03` + Static `01 r g b` | Rainbow `02 FF brightness speed` | Breath `03 hue FF brightness speed`

- [ ] **Step 1: Tests** : un test par forme ci-dessus avec le préfixe exact attendu, p. ex. `custom_knob_gradient` : knobs[3] = VolumeGradient(#000000,#ffffff) → paquet 0, octets `[2 + 3*7 .. 2 + 4*7]` == `02 00 00 00 FF FF FF` ; `custom_slider_volume_gradient` (#ff8000 → `03 FF 80 00 FF 80 00`) ; `custom_emits_four_packets_in_order` (octet 1 = `02, 01, 00, 03`) ; `all_wave_bytes` ; `logo_breath_bytes` ; `packets_are_64_bytes`.
- [ ] **Step 2:** `cargo test -p angband-core lighting_pro` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** `cargo test -p angband-core lighting_pro` → PASS.
- [ ] **Step 5:** Commit `feat(core): encodage de l'éclairage Pro`.

---

### Task 6: Décodage des entrées et transport HID

**Files:**
- Create: `crates/angband-hid/src/input.rs`, `crates/angband-hid/src/device.rs`

**Interfaces — Produces:**
```rust
pub enum InputEvent { Analog { index: u8, value: u8 }, Button { index: u8, pressed: bool } }
pub fn decode(report: &[u8]) -> Option<InputEvent>;   // [01, idx, val] → Analog ; [02, idx, 1|0] → Button ; sinon None
pub enum DeviceEvent { Connected { serial: String }, Input { input: InputEvent, initial: bool }, Disconnected }
pub struct PanelLink;  // possède le thread lecteur/scanner
impl PanelLink {
    pub fn start(events: crossbeam_channel::Sender<DeviceEvent>) -> Self;
    pub fn send(&self, packets: Vec<Packet>);       // file d'écriture ; l'écriture se fait sur le thread du lien
}
```
Comportement : scan `hidapi` toutes les 2 s quand déconnecté ; à l'ouverture, émettre `Connected` (serial = chaîne de série HID), écrire `init_packet()` ; les entrées reçues dans les 500 ms suivant l'init sont `initial: true` (l'appareil renvoie alors la position de chaque commande) ; une erreur de lecture/écriture ⇒ `Disconnected` puis retour au scan. La machine à états (Disconnected → Opening → Connected → Disconnected) est une fonction pure `fn step(state, Observation) -> (state, Vec<Action>)` testable sans matériel.

- [ ] **Step 1: Tests** : `decode_analog` (`[1,6,200,…]` → Analog{6,200}), `decode_button` (`[2,3,1]` → pressed, `[2,3,0]` → released), `decode_garbage_is_none` (`[9,…]`, `[]`), `reconnect_state_machine` (Review Focus 1 : séquence ouverture OK → erreur de lecture → `Disconnected` émis, retour au scan → réouverture → `Connected` + `init_packet` réécrit + éclairage demandé à nouveau), `initial_window` (entrée à t+100 ms → initial, à t+600 ms → non).
- [ ] **Step 2:** `cargo test -p angband-hid` → FAIL.
- [ ] **Step 3:** Implémenter `input.rs`, la machine à états, puis le thread `hidapi` autour.
- [ ] **Step 4:** `cargo test -p angband-hid` → PASS.
- [ ] **Step 5:** Commit `feat(hid): décodage des entrées et lien USB avec reconnexion`.

---

### Task 7: Moteur (dispatch, profils, coalescence)

**Files:**
- Create: `crates/angband-core/src/backend.rs`, `crates/angband-core/src/engine.rs`

**Interfaces:**
- Consumes: Tasks 2, 4, 5 (`encode_pro`) ; `InputEvent`, `DeviceEvent`, `Packet` de `angband-hid` (dépendance à sens unique : `angband-core` → `angband-hid`, jamais l'inverse).
- Produces:
```rust
pub trait Backend: Send {
    fn set_app_volume(&mut self, apps: &[String], device: Option<&str>, level: f32) -> Result<(), BackendError>;
    fn set_focus_volume(&mut self, level: f32) -> Result<(), BackendError>;
    fn set_device_volume(&mut self, device: Option<&str>, level: f32) -> Result<(), BackendError>;
    fn mute_app(&mut self, app: &str, mode: MuteMode) -> Result<(), BackendError>;
    fn mute_device(&mut self, device: Option<&str>, mode: MuteMode) -> Result<(), BackendError>;
    fn set_default_device(&mut self, id: &str) -> Result<(), BackendError>;
    fn toggle_default_device(&mut self, ids: &[String]) -> Result<(), BackendError>;
    fn media(&mut self, key: MediaKey) -> Result<(), BackendError>;
    fn keystroke(&mut self, keys: &str) -> Result<(), BackendError>;
    fn run(&mut self, command: &str) -> Result<(), BackendError>;
    fn end_program(&mut self, target: &EndTarget) -> Result<(), BackendError>;
    fn send_lighting(&mut self, packets: Vec<Packet>);
}
pub enum BackendError { TargetNotFound(String), NotSupportedYet(&'static str), Os(String) }
pub enum EngineInput { Device(DeviceEvent), SwitchProfile(String), ConfigReplaced(Config) }
pub enum EngineOutput { ProfileChanged { serial: String, name: String }, ConfigChanged(Config) }
pub struct Engine<B: Backend> { .. }
impl<B: Backend> Engine<B> {
    pub fn new(config: Config, backend: B) -> Self;
    pub fn handle(&mut self, input: EngineInput, now: Instant) -> Vec<EngineOutput>;
    pub fn handle_batch(&mut self, inputs: Vec<EngineInput>, now: Instant) -> Vec<EngineOutput>; // coalescence
}
pub fn run_engine<B: Backend>(engine: Engine<B>, rx: Receiver<EngineInput>, out: Sender<EngineOutput>); // boucle : recv bloquant, puis try_iter pour vider, puis handle_batch
```
Règles :
- Analogique : `analog_level` puis action du profil courant. OBS/Voicemeeter ⇒ `NotSupportedYet`.
- Bouton : `Debouncer::accept` puis action ; `Profile{name}` ⇒ changement de profil interne.
- Changement de profil (bouton, `SwitchProfile`, ou tray) : `current_profile` mis à jour, `send_lighting(encode_pro(..))`, puis **réapplication immédiate** des dernières positions connues de chaque commande analogique (règle audio) ; émet `ProfileChanged` et `ConfigChanged` (pour sauvegarde).
- `Connected` : envoie l'éclairage du profil courant. Entrées `initial` : appliquées comme les autres (règle audio).
- Coalescence : dans `handle_batch`, pour les `Analog`, seule la dernière valeur par index est appliquée ; boutons et autres entrées gardent leur ordre.
- `TargetNotFound` : journalisé au niveau `debug` une fois par cible jusqu'à ce que la cible réussisse à nouveau (pas de spam) ; aucune mise en cache de la cible.
- Profil inexistant : `warn!` et rien d'autre.

- [ ] **Step 1: Tests** avec un `FakeBackend` qui enregistre les appels :
  - `slider_sets_app_volume` (profil profile1, Analog{6,255} → `set_app_volume(["firefox.exe"], None, 1.0)`).
  - `log_setting_applies` (Analog{6,128} → niveau ≈0.0914).
  - `button_switches_profile_and_relights` (Button{0,pressed} → profil `Salon`, `send_lighting` appelé avec les paquets de Salon, sortie `ProfileChanged`).
  - `profile_switch_reapplies_positions` (Analog{5,100} puis passage à Salon → `set_app_volume(["Govee-ordinateur.exe"], None, analog_level(100,..))`).
  - `debounced_button` (deux appuis à 10 ms d'écart → une seule action).
  - `coalesces_analog_bursts` (Review Focus 3 : batch de 50 Analog{6,x} → un seul `set_app_volume` avec la dernière valeur).
  - `missing_target_is_silent_and_retried` (Review Focus 2 : backend renvoie `TargetNotFound` 3 fois puis Ok → 4 appels effectués, aucune panique).
  - `unknown_profile_is_ignored` (Review Focus 5).
  - `connected_sends_lighting`.
- [ ] **Step 2:** `cargo test -p angband-core engine` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** `cargo test -p angband-core engine` → PASS.
- [ ] **Step 5:** Commit `feat(core): moteur d'actions et profils`.

---

### Task 8: Backend Windows — audio

**Files:**
- Create: `crates/angband-win/src/audio.rs`, `crates/angband-win/src/policy_config.rs`, `crates/angband-win/src/focus.rs`

**Interfaces — Produces:** `pub struct WinAudio` avec les méthodes audio de `Backend` (même signatures, en `pub fn`) ; `pub fn list_devices() -> Vec<AudioDevice { id: String, name: String, flow: Flow /*Render|Capture*/ }>` (servira au plan 3) ; `pub fn foreground_exe() -> Option<String>`.

Choix fixés :
- COM initialisé en MTA sur le thread du moteur (`WinAudio::new()` est appelé sur ce thread).
- `set_app_volume` : énumérer les endpoints de rendu actifs (ou seulement `device` s'il est donné), `IAudioSessionManager2::GetSessionEnumerator`, pour chaque session : pid → nom d'exe (`QueryFullProcessImageNameW`), comparaison **insensible à la casse** du nom de fichier ; `ISimpleAudioVolume::SetMasterVolume(level)`. Aucune session ⇒ `TargetNotFound`. Résolution à chaque appel (Review Focus 2).
- `set_focus_volume` : `foreground_exe()` (`GetForegroundWindow` → `GetWindowThreadProcessId` → exe) puis comme `set_app_volume`.
- `set_device_volume` : `IAudioEndpointVolume::SetMasterVolumeLevelScalar` ; `None` ⇒ sortie par défaut (`eRender`, `eMultimedia`) ; un id de capture est accepté (micro).
- Mute : `SetMute` sur sessions/endpoint ; Toggle = inverse de l'état lu.
- Défaut : interface COM non documentée `IPolicyConfig` (CLSID `870af99c-171d-4f9e-af0d-e63df40c2bc9`, IID `f8679f50-850a-41cf-9c72-430f290290c8`), `SetDefaultEndpoint(id, role)` pour les 3 rôles. Toggle = passe au suivant de la liste après le défaut actuel (ou au premier).

- [ ] **Step 1: Tests** (ignorés en CI par `#[cfg_attr(not(feature = "hw"), ignore)]`, lancés en local avec `--features hw`) : `lists_default_render_device`, `foreground_exe_is_some`. Test pur non ignoré : `exe_match_is_case_insensitive` (`matches_exe("C:\\x\\Spotify.exe", "spotify.EXE")`).
- [ ] **Step 2:** `cargo test -p angband-win` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** `cargo test -p angband-win` → PASS ; `cargo test -p angband-win --features hw -- --include-ignored` → PASS sur le PC de Jean.
- [ ] **Step 5:** Commit `feat(win): contrôle audio Windows`.

---

### Task 9: Backend Windows — clavier, média, programmes, et assemblage

**Files:**
- Create: `crates/angband-win/src/input.rs`, `crates/angband-win/src/process.rs`, `crates/angband-win/src/backend.rs`

**Interfaces — Produces:** `pub fn parse_keys(s: &str) -> Result<Vec<VirtualKey>, KeyParseError>` ; `pub struct WinBackend { audio: WinAudio, lighting: Box<dyn FnMut(Vec<Packet>) + Send> }` implémentant `Backend` ; `pub fn WinBackend::new(lighting: impl FnMut(Vec<Packet>) + Send + 'static) -> Self`.

Choix fixés :
- `parse_keys` : jetons séparés par `+`, espaces ignorés, insensible à la casse ; modificateurs `ctrl|control`, `shift`, `alt`, `win|windows|meta` ; touches : lettres, chiffres, `f1`–`f24`, `space`, `enter`, `tab`, `esc|escape`, `backspace`, `delete|del`, `insert`, `home`, `end`, `pageup`, `pagedown`, `up|down|left|right`, `printscreen`. Envoi `SendInput` : modificateurs enfoncés, touche, relâchement en ordre inverse.
- `media` : `VK_MEDIA_PLAY_PAUSE`, `VK_MEDIA_STOP`, `VK_MEDIA_PREV_TRACK`, `VK_MEDIA_NEXT_TRACK`, `VK_VOLUME_MUTE` via `SendInput`.
- `run` : si la chaîne (sans guillemets) est un fichier/dossier existant ou une URL ⇒ `ShellExecuteW("open")` ; sinon `CreateProcessW` avec la ligne de commande telle quelle, `CREATE_NO_WINDOW`. Jamais via `cmd /c`.
- `end_program` : Focused ⇒ pid de `GetForegroundWindow` ; Named ⇒ tous les processus dont l'exe correspond (insensible à la casse) ; `TerminateProcess`.

- [ ] **Step 1: Tests** purs : `parse_ctrl_shift_a`, `parse_with_spaces` (`"ctrl + alt + delete"`), `parse_function_key` (`"F13"`), `parse_rejects_unknown` (`"ctrl+banana"` → Err), `run_detects_existing_path` (fonction pure `classify_run(cmd, exists: impl Fn(&Path)->bool)` → `Shell` / `CommandLine`).
- [ ] **Step 2:** `cargo test -p angband-win` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** `cargo test -p angband-win` → PASS.
- [ ] **Step 5:** Commit `feat(win): clavier, touches média et programmes`.

---

### Task 10: Appli de la zone de notification

**Files:**
- Modify: `app/src/main.rs`, `app/Cargo.toml`, `app/tauri.conf.json`, `app/capabilities/default.json`
- Create: `app/src/official.rs`, `app/src/bootstrap.rs`, `app/icons/` (icône simple : une molette stylisée)

**Interfaces:**
- Consumes: `store::{load, save, config_path}`, `legacy::{import_legacy, legacy_save_path}`, `Engine`, `run_engine`, `PanelLink`, `WinBackend`.
- Produces: `fn bootstrap() -> Config` (charge `config.json`, sinon importe `save.json` et sauvegarde, sinon config vide) ; `official::{is_running() -> bool, autostart_entry() -> Option<String>, disable_autostart(cfg: &mut Settings), restore_autostart(cfg: &mut Settings)}`.

Comportement :
- Instance unique (`tauri-plugin-single-instance`).
- Threads : lien HID → canal → moteur (thread dédié, COM MTA) ; sorties du moteur → sauvegarde de la config (regroupée : au plus une écriture par seconde) et mise à jour du menu.
- Menu du tray : profils de l'appareil (coche sur le courant, clic = `SwitchProfile`), séparateur, « Démarrer avec Windows » (case, `tauri-plugin-autostart`), « Réactiver le logiciel PCPanel officiel » (visible seulement si `official_autostart_backup` est rempli), « Quitter ». Info-bulle : `Angband — <profil courant>` ou `Angband — PCPanel non connectée`.
- Officiel : valeur `PCPanel Software` dans `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Au premier lancement, si elle existe ou si `PCPanel.exe` tourne : boîte de dialogue « Le logiciel PCPanel officiel est actif. Le fermer et désactiver son démarrage automatique ? (réversible depuis le menu d'Angband) ». Oui ⇒ sauvegarder la valeur dans `official_autostart_backup`, supprimer la valeur Run, terminer `PCPanel.exe`. « Réactiver » ⇒ restaurer la valeur, vider le backup.
- Journaux : `tracing` vers `%APPDATA%\Angband\logs\angband.log` (rotation quotidienne, 7 fichiers).

- [ ] **Step 1: Tests** : `bootstrap` découpé en fonction pure `choose_source(config_exists, legacy_exists) -> Source { Existing, ImportLegacy, Empty }` + test des 3 cas ; `official::parse_run_value` reconnaît `"C:\...\PCPanel.exe" quiet`.
- [ ] **Step 2:** `cargo test -p angband-app` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** `cargo test --workspace` → PASS ; `cargo tauri build` → installeur `.msi`/`.exe` produit dans `target/release/bundle/`.
- [ ] **Step 5: Point d'étape avec Jean (manuel)** — lancer `cargo tauri dev`, accepter la désactivation de l'officiel, puis vérifier avec Jean :
  - les 3 profils apparaissent dans le menu ; bouton 1 → Salon : couleurs orange, bouton 1 → retour profile1 ;
  - slider 2 (firefox), 3 (Spotify), 4 (Discord) et slider 1 (appli au premier plan) changent le volume dans le mélangeur Windows, sans latence perceptible ;
  - molette 4 (index 3) règle le volume général, son éclairage suit (dégradé) ;
  - boutons média précédent / lecture / suivant sur Spotify ;
  - profil Salon : sliders → ampoules Govee (via les variateurs existants), boutons 3–5 → scènes ;
  - débrancher / rebrancher la PCPanel → tout repart ;
  - Spotify fermé puis relancé → son slider marche à nouveau ;
  - « Réactiver le logiciel PCPanel officiel » remet bien la valeur Run.
  Consigner les écarts et les corriger avant le commit.
- [ ] **Step 6:** Commit `feat(app): appli de la zone de notification` puis `git push`. Vérifier la CI verte (`gh run watch`).

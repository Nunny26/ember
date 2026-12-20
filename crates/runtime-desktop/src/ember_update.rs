//! Ember's own updates, from the GitHub releases of [`REPO`].
//!
//! Every release carries `ember-update.json` beside its files:
//!
//! ```json
//! {"version": "1.1.0", "notes": "...", "files": [
//!    {"asset": "phoenix.dll", "to": "loader", "sha256": "...", "size": 123},
//!    {"asset": "ember.exe", "to": "launcher", "sha256": "...", "size": 123},
//!    {"asset": "game-activity-toggle.wasm", "to": "plugins", "sha256": "...", "size": 123}
//! ]}
//! ```
//!
//! A check a little after Discord starts (and every few hours after that)
//! downloads a newer release into `update\` beside the launcher, checks every
//! file's SHA-256, and writes `update\ready.txt`: the version, then one
//! `asset<TAB>destination` line per file. The launcher moves the files into
//! place on its next start, before Discord loads anything from them
//! (`crates/inject/src/main.rs`, `apply_staged`). So the restart the notice
//! and the About page offer finishes the update, and so does the next normal
//! start if the user carries on.

use std::{
   fmt::Write as _,
   fs,
   io::Write as _,
   path::{
      Path,
      PathBuf,
   },
   sync::{
      Mutex,
      PoisonError,
      atomic::{
         AtomicBool,
         Ordering,
      },
   },
   thread,
   time::Duration,
};

use phoenix_runtime::fetch;
use serde::Deserialize;
use sha2::{
   Digest as _,
   Sha256,
};

/// This build's version. A release must raise it: installs only take a
/// release whose version is higher.
pub const VERSION: &str = "1.1.0";
/// Where releases are published.
pub const REPO: &str = "Nunny26/ember";
const MANIFEST: &str = "ember-update.json";
/// Under [`fetch::LIMIT`], which caps one response.
const CHUNK: u64 = 4 << 20;
/// Long enough that the check never competes with Discord's own start.
const FIRST_CHECK: Duration = Duration::from_secs(20);
const RECHECK: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
   Idle,
   Checking,
   UpToDate,
   Downloading { version: String, done: u64, total: u64 },
   /// Staged for the launcher; a restart applies it.
   Ready { version: String },
   Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::Idle);
static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
struct Manifest {
   version: String,
   files:   Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
   asset:  String,
   to:     String,
   sha256: String,
   size:   u64,
}

pub fn state() -> State {
   STATE.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn set(state: State) {
   *STATE.lock().unwrap_or_else(PoisonError::into_inner) = state;
   crate::settings::refresh();
}

/// The version this build reports, which `EMBER_UPDATE_AS` can lower to test
/// an update.
fn running() -> String {
   std::env::var("EMBER_UPDATE_AS").unwrap_or_else(|_| VERSION.to_owned())
}

/// Starts the background checks. Called once Discord has started.
pub fn start() {
   if let Some(version) = staged_version() {
      // Downloaded by an earlier start whose restart hasn't happened yet.
      set(State::Ready { version });
      return;
   }
   thread::spawn(|| {
      thread::sleep(FIRST_CHECK);
      loop {
         check(true);
         if matches!(state(), State::Ready { .. }) {
            return;
         }
         thread::sleep(RECHECK);
      }
   });
}

/// The About page's Check for Updates.
pub fn check_now() {
   thread::spawn(|| check(false));
}

/// Restarts Discord through the launcher, which applies the staged update.
pub fn restart() {
   crate::restart_after_update();
}

fn check(background: bool) {
   if BUSY.swap(true, Ordering::AcqRel) {
      return;
   }
   if !background {
      set(State::Checking);
   }
   let result = check_inner();
   BUSY.store(false, Ordering::Release);
   match result {
      Ok(Some(version)) => {
         log::info!("ember update: {version} is staged");
         set(State::Ready {
            version: version.clone(),
         });
         announce(&version);
      },
      Ok(None) => set(State::UpToDate),
      Err(err) => {
         log::warn!("ember update: {err}");
         // A failed background check stays quiet; the About page shows it.
         set(State::Failed(err));
      },
   }
}

/// The newer version it staged, or `None` when this build is current.
fn check_inner() -> Result<Option<String>, String> {
   let url = format!("https://github.com/{REPO}/releases/latest/download/{MANIFEST}");
   let body = fetch::get(&url).map_err(|err| format!("couldn't reach GitHub: {err}"))?;
   let manifest: Manifest =
      serde_json::from_slice(&body).map_err(|err| format!("{MANIFEST} didn't parse: {err}"))?;
   if !newer(&manifest.version, &running()) {
      return Ok(None);
   }
   let dirs = Dirs::find()?;
   let staging = dirs.launcher.with_file_name("update");
   // A partial download from an earlier try is started over.
   let _ = fs::remove_dir_all(&staging);
   fs::create_dir_all(&staging).map_err(|err| format!("{}: {err}", staging.display()))?;
   let total = manifest.files.iter().map(|file| file.size).sum();
   let mut done = 0;
   let mut ready = format!("{}\n", manifest.version);
   for file in &manifest.files {
      // Only plain names: the manifest never picks a folder of its own.
      if file.asset.contains(['/', '\\', ':']) || file.asset.starts_with('.') {
         return Err(format!("the release names an odd file, {:?}", file.asset));
      }
      let to = dirs.destination(file)?;
      let url = format!(
         "https://github.com/{REPO}/releases/download/v{}/{}",
         manifest.version, file.asset
      );
      download(&url, &staging.join(&file.asset), file, |got| {
         set(State::Downloading {
            version: manifest.version.clone(),
            done: done + got,
            total,
         });
      })?;
      done += file.size;
      let _ = writeln!(ready, "{}\t{}", file.asset, to.display());
   }
   // Written last, so the launcher never sees a half-downloaded update.
   fs::write(staging.join("ready.txt"), ready).map_err(|err| err.to_string())?;
   Ok(Some(manifest.version))
}

/// The version staged in `update\ready.txt`, if any.
fn staged_version() -> Option<String> {
   let dirs = Dirs::find().ok()?;
   let ready = fs::read_to_string(dirs.launcher.with_file_name("update").join("ready.txt")).ok()?;
   let version = ready.lines().next()?.trim().to_owned();
   newer(&version, &running()).then_some(version)
}

/// Where each kind of file goes.
struct Dirs {
   /// The launcher that started this Discord, which applies the update.
   launcher: PathBuf,
   /// This `phoenix.dll`.
   loader:   PathBuf,
   plugins:  PathBuf,
}

impl Dirs {
   fn find() -> Result<Self, String> {
      let launcher = phoenix_ui_desktop::launcher()
         .ok_or("Ember's launcher isn't installed, so there's nothing to update")?;
      let loader = crate::managed::loaded_path()?;
      let plugins = phoenix_runtime::state()
         .map(|state| state.plugins_dir())
         .ok_or("Ember's plugin folder isn't known yet")?;
      Ok(Self {
         launcher,
         loader,
         plugins,
      })
   }

   fn destination(&self, file: &Asset) -> Result<PathBuf, String> {
      match file.to.as_str() {
         "loader" => Ok(self.loader.clone()),
         "launcher" => Ok(self.launcher.clone()),
         "plugins" => Ok(self.plugins.join(&file.asset)),
         other => Err(format!("the release puts {} in {other:?}", file.asset)),
      }
   }
}

/// Downloads `url` to `to` in ranges, then checks its size and SHA-256.
fn download(url: &str, to: &Path, file: &Asset, progress: impl Fn(u64)) -> Result<(), String> {
   // GitHub answers a release download with a redirect to a signed URL, which
   // every range then asks for directly.
   let url = resolve(url)?;
   let mut out = fs::File::create(to).map_err(|err| format!("{}: {err}", to.display()))?;
   let mut hash = Sha256::new();
   let mut got = 0;
   while got < file.size {
      let range = format!("bytes={got}-{}", (got + CHUNK).min(file.size) - 1);
      let chunk = fetch::get_with(&url, vec![("Range".to_owned(), range)])
         .or_else(|_| {
            thread::sleep(Duration::from_secs(2));
            fetch::get_with(&url, vec![(
               "Range".to_owned(),
               format!("bytes={got}-{}", (got + CHUNK).min(file.size) - 1),
            )])
         })
         .map_err(|err| format!("{} didn't download: {err}", file.asset))?;
      if chunk.is_empty() || got + chunk.len() as u64 > file.size {
         return Err(format!("GitHub sent {} bytes of {} at {got}", chunk.len(), file.asset));
      }
      hash.update(&chunk);
      out.write_all(&chunk).map_err(|err| err.to_string())?;
      got += chunk.len() as u64;
      progress(got);
   }
   out.flush().map_err(|err| err.to_string())?;
   let digest = hash.finalize().iter().fold(String::new(), |mut hex, byte| {
      let _ = write!(hex, "{byte:02x}");
      hex
   });
   if !digest.eq_ignore_ascii_case(&file.sha256) {
      return Err(format!("{} doesn't match its SHA-256", file.asset));
   }
   Ok(())
}

/// Where `url` redirects to, or `url` when it doesn't.
fn resolve(url: &str) -> Result<String, String> {
   let mut url = url.to_owned();
   for _ in 0..5 {
      let response = fetch::send(&fetch::Request {
         url:              url.clone(),
         method:           "HEAD".to_owned(),
         headers:          Vec::new(),
         body:             None,
         follow_redirects: false,
      })
      .map_err(|err| format!("couldn't reach GitHub: {err}"))?;
      if !(300..400).contains(&response.status) {
         return Ok(url);
      }
      let next = response
         .headers
         .iter()
         .find(|(name, _)| name.eq_ignore_ascii_case("location"))
         .map(|(_, value)| value.clone())
         .ok_or("GitHub redirected without saying where")?;
      if !next.starts_with("https://") {
         return Err(format!("GitHub redirected to {next}"));
      }
      url = next;
   }
   Err("GitHub redirected too many times".to_owned())
}

/// Whether dotted version `a` is higher than `b`.
fn newer(a: &str, b: &str) -> bool {
   let parts = |version: &str| -> Vec<u64> {
      version
         .trim()
         .trim_start_matches('v')
         .split('.')
         .map(|part| part.parse().unwrap_or(0))
         .collect()
   };
   let (a, b) = (parts(a), parts(b));
   for i in 0..a.len().max(b.len()) {
      let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
      if x != y {
         return x > y;
      }
   }
   false
}

fn announce(version: &str) {
   let body = format!("Ember {version} is ready. Restart Discord to finish updating.");
   let notice = crate::notices::Notice {
      actions: vec![crate::notices::NoticeAction::new("Restart", true, restart)],
      duration: None,
      ..crate::notices::Notice::plain("Ember", "Update ready", Some(&body))
   };
   thread::spawn(move || {
      crate::notices::wait_ready(crate::channel_gate::BANNER_WAIT);
      if crate::notices::show(notice).is_none() {
         phoenix_ui_desktop::notify("Ember update ready", Some(&body));
      }
   });
}

/// The About page's line for the current state.
pub fn describe() -> String {
   match state() {
      State::Idle => "Ember checks GitHub for updates a little after Discord starts.".to_owned(),
      State::Checking => "Checking for updates...".to_owned(),
      State::UpToDate => "You're on the newest version.".to_owned(),
      State::Downloading {
         version,
         done,
         total,
      } => {
         let percent = if total == 0 { 0 } else { done * 100 / total };
         format!("Downloading Ember {version}... {percent}%")
      },
      State::Ready { version } => {
         format!("Ember {version} is downloaded. Restart Discord to finish updating.")
      },
      State::Failed(err) => format!("Couldn't check for updates: {err}"),
   }
}

#[cfg(test)]
mod tests {
   use super::newer;

   #[test]
   fn compares_versions() {
      assert!(newer("1.1.0", "1.0"));
      assert!(newer("v1.10.0", "1.9.9"));
      assert!(!newer("1.1.0", "1.1"));
      assert!(!newer("1.0.9", "1.1.0"));
   }
}

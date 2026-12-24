//! Ember's own updates, from the GitHub releases of [`REPO`].
//!
//! A release holds one file, `ember-dist.zip`: the folder new installs unpack.
//! GitHub's API gives the newest release's version (its tag) and the zip's size
//! and SHA-256.
//!
//! A check a little after Discord starts (and every few hours after that)
//! downloads a newer release into `update\` beside the launcher, checks the
//! zip's SHA-256, unpacks the files that differ from the installed ones, and
//! writes `update\ready.txt`: the version, then one `asset<TAB>destination`
//! line per file. An unchanged launcher is left alone, so antivirus has no new
//! copy to judge. The launcher moves the files into place on its next start,
//! before Discord loads anything from them (`crates/inject/src/main.rs`,
//! `apply_staged`). So the restart the notice and the About page offer
//! finishes the update, and so does the next normal
//! start if the user carries on.

use std::{
   fmt::Write as _,
   fs,
   io::{
      Read as _,
      Write as _,
   },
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
pub const VERSION: &str = "1.3.2";
/// Where releases are published.
pub const REPO: &str = "Nunny26/ember";
const ZIP: &str = "ember-dist.zip";
/// More than any file a release holds, so a bad zip can't fill the disk.
const MAX_FILE: u64 = 256 << 20;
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

/// What GitHub's API says about a release.
#[derive(Deserialize)]
struct Release {
   tag_name: String,
   assets:   Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
   name:                 String,
   size:                 u64,
   /// `sha256:<hex>`.
   digest:               Option<String>,
   browser_download_url: String,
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
   let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
   // GitHub's API refuses requests without a User-Agent.
   let headers = vec![
      ("User-Agent".to_owned(), "ember".to_owned()),
      ("Accept".to_owned(), "application/vnd.github+json".to_owned()),
   ];
   let body =
      fetch::get_with(&url, headers).map_err(|err| format!("couldn't reach GitHub: {err}"))?;
   let release: Release = serde_json::from_slice(&body)
      .map_err(|err| format!("GitHub's release details didn't parse: {err}"))?;
   let version = release.tag_name.trim_start_matches('v').to_owned();
   if !newer(&version, &running()) {
      return Ok(None);
   }
   let zip = release
      .assets
      .iter()
      .find(|asset| asset.name == ZIP)
      .ok_or_else(|| format!("release {version} has no {ZIP}"))?;
   let dirs = Dirs::find()?;
   let staging = dirs.launcher.with_file_name("update");
   // A partial download from an earlier try is started over.
   let _ = fs::remove_dir_all(&staging);
   fs::create_dir_all(&staging).map_err(|err| format!("{}: {err}", staging.display()))?;
   let archive = staging.join(ZIP);
   download(&archive, zip, |done| {
      set(State::Downloading {
         version: version.clone(),
         done,
         total: zip.size,
      });
   })?;
   let files = unpack(&archive, &staging, |entry| dirs.destination(entry))?;
   let _ = fs::remove_file(&archive);
   if files.is_empty() {
      // Every file is already the release's.
      let _ = fs::remove_dir_all(&staging);
      return Ok(None);
   }
   let mut ready = format!("{version}\n");
   for (asset, to) in files {
      let _ = writeln!(ready, "{asset}\t{}", to.display());
   }
   // Written last, so the launcher never sees a half-downloaded update.
   fs::write(staging.join("ready.txt"), ready).map_err(|err| err.to_string())?;
   Ok(Some(version))
}

/// Unpacks the entries of `archive` that `destination` places and that differ
/// from the file already there into `staging`. Gives each one's name in
/// `staging` and where it goes.
fn unpack(
   archive: &Path,
   staging: &Path,
   destination: impl Fn(&str) -> Option<(String, PathBuf)>,
) -> Result<Vec<(String, PathBuf)>, String> {
   let file = fs::File::open(archive).map_err(|err| format!("{ZIP}: {err}"))?;
   let mut zip = zip::ZipArchive::new(file).map_err(|err| format!("{ZIP} didn't open: {err}"))?;
   let mut files = Vec::new();
   for index in 0..zip.len() {
      let entry = zip
         .by_index(index)
         .map_err(|err| format!("{ZIP} didn't unpack: {err}"))?;
      // Windows PowerShell zips folders with backslashes.
      let name = entry
         .name()
         .map_err(|err| format!("{ZIP} names an odd file: {err}"))?
         .replace('\\', "/");
      let Some((asset, to)) = destination(&name) else {
         continue;
      };
      let size = entry.size();
      if size > MAX_FILE {
         return Err(format!("{name} in {ZIP} is too large"));
      }
      let mut bytes = Vec::new();
      entry
         .take(MAX_FILE)
         .read_to_end(&mut bytes)
         .map_err(|err| format!("{name} didn't unpack: {err}"))?;
      if bytes.len() as u64 != size {
         return Err(format!("{name} in {ZIP} is cut short"));
      }
      if fs::read(&to).is_ok_and(|installed| installed == bytes) {
         continue;
      }
      fs::write(staging.join(&asset), &bytes).map_err(|err| format!("{asset}: {err}"))?;
      files.push((asset, to));
   }
   Ok(files)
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

   /// The staged name and the place of zip entry `entry`, or `None` for one
   /// installs don't use, such as the README.
   fn destination(&self, entry: &str) -> Option<(String, PathBuf)> {
      match entry {
         "phoenix.dll" => Some((entry.to_owned(), self.loader.clone())),
         "ember.exe" => Some((entry.to_owned(), self.launcher.clone())),
         _ => {
            // Only plain names: a zip never picks a folder of its own.
            let name = entry.strip_prefix("plugins/")?;
            let plain = name.ends_with(".wasm")
               && !name.starts_with('.')
               && !name.contains(['/', '\\', ':']);
            plain.then(|| (name.to_owned(), self.plugins.join(name)))
         },
      }
   }
}

/// Downloads `file` to `to` in ranges, then checks its size and SHA-256.
fn download(to: &Path, file: &Asset, progress: impl Fn(u64)) -> Result<(), String> {
   let expected = file
      .digest
      .as_deref()
      .and_then(|digest| digest.strip_prefix("sha256:"))
      .ok_or_else(|| format!("GitHub gave no SHA-256 for {}", file.name))?;
   // GitHub answers a release download with a redirect to a signed URL, which
   // every range then asks for directly.
   let url = resolve(&file.browser_download_url)?;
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
         .map_err(|err| format!("{} didn't download: {err}", file.name))?;
      if chunk.is_empty() || got + chunk.len() as u64 > file.size {
         return Err(format!("GitHub sent {} bytes of {} at {got}", chunk.len(), file.name));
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
   if !digest.eq_ignore_ascii_case(expected) {
      return Err(format!("{} doesn't match its SHA-256", file.name));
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
   use std::{
      fs,
      path::PathBuf,
   };

   use super::{
      Dirs,
      Release,
      ZIP,
      newer,
      unpack,
   };

   /// Unpacks a real release zip, whose path is in `EMBER_TEST_ZIP`.
   #[test]
   fn unpacks_only_what_changed() {
      let Some(archive) = std::env::var_os("EMBER_TEST_ZIP").map(PathBuf::from) else {
         return;
      };
      let root = std::env::temp_dir().join(format!("ember-unpack-{}", std::process::id()));
      let staging = root.join("update");
      let dirs = Dirs {
         launcher: root.join("ember.exe"),
         loader:   root.join("phoenix.dll"),
         plugins:  root.join("plugins"),
      };
      fs::create_dir_all(&staging).unwrap();
      fs::create_dir_all(&dirs.plugins).unwrap();
      // The launcher is left out: antivirus may remove the copy mid-test.
      let place = |entry: &str| {
         dirs.destination(entry)
            .filter(|(name, _)| name != "ember.exe")
      };
      let first = unpack(&archive, &staging, place).unwrap();
      assert!(first.iter().any(|(name, _)| name == "phoenix.dll"));
      assert!(first.iter().any(|(name, _)| name == "ping-banners.wasm"));
      assert!(!first.iter().any(|(name, _)| name.contains("README")));
      for (name, to) in &first {
         fs::rename(staging.join(name), to).unwrap();
      }
      assert!(unpack(&archive, &staging, place).unwrap().is_empty());
      fs::remove_dir_all(&root).unwrap();
   }

   /// Reads GitHub's real answer, saved in the file `EMBER_TEST_RELEASE` names.
   #[test]
   fn reads_the_release_details() {
      let Some(path) = std::env::var_os("EMBER_TEST_RELEASE") else {
         return;
      };
      let release: Release = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
      assert!(newer(&release.tag_name, "1.0.0"));
      let zip = release.assets.iter().find(|asset| asset.name == ZIP).unwrap();
      assert!(zip.size > 0 && zip.browser_download_url.starts_with("https://github.com/"));
      let digest = zip.digest.as_deref().unwrap().strip_prefix("sha256:").unwrap();
      assert_eq!(digest.len(), 64);
   }

   #[test]
   fn places_only_known_files() {
      let dirs = Dirs {
         launcher: PathBuf::from("l"),
         loader:   PathBuf::from("d"),
         plugins:  PathBuf::from("p"),
      };
      assert!(dirs.destination("ember.exe").is_some());
      assert!(dirs.destination("plugins/view-raw.wasm").is_some());
      for odd in ["README.md", "plugins/../x.wasm", "plugins/a/b.wasm", "plugins/x.exe", "x.wasm"] {
         assert!(dirs.destination(odd).is_none(), "{odd}");
      }
   }

   #[test]
   fn compares_versions() {
      assert!(newer("1.1.0", "1.0"));
      assert!(newer("v1.10.0", "1.9.9"));
      assert!(!newer("1.1.0", "1.1"));
      assert!(!newer("1.0.9", "1.1.0"));
   }
}

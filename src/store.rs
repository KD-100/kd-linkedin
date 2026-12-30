//! What is kept on this computer: settings and drafts, in one small file. What
//! LinkedIn shows is never written to it, and the sign-in stays with WebKit.
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::watch;

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}

/// Something an agent wrote. The user puts it on LinkedIn.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Draft {
    pub id: u64,
    pub made: i64,
    /// post, message or comment
    pub kind: String,
    /// The page it belongs on, or empty for a new post
    pub url: String,
    pub to: String,
    pub text: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    /// Which warning the user accepted, and when
    pub accepted: i64,
    pub accepted_at: i64,
    /// Names the storage WebKit keeps the sign-in in
    window: String,
    /// Who is signed in: the end of the profile's address, and the name
    pub slug: String,
    pub name: String,
    pub signed_in: bool,
    /// read or draft; anything else is closed
    pub access: String,
    pub drafts: Vec<Draft>,
    next_draft: u64,
    /// Pages opened for agents on this day
    pub day: i64,
    pub pages: u32,
}

impl Data {
    pub fn may_read(&self) -> bool {
        self.access == "read" || self.access == "draft"
    }
}

pub struct Store {
    data: Mutex<Data>,
    home: PathBuf,
    bell: watch::Sender<u64>,
}

impl Store {
    pub fn open(home: &Path) -> Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(home).with_context(|| format!("can't make {}", home.display()))?;
        std::fs::set_permissions(home, std::fs::Permissions::from_mode(0o700))?;
        let path = home.join("linkedin.json");
        let data = match std::fs::read(&path) {
            Ok(text) => serde_json::from_slice(&text).with_context(|| format!("{} is damaged", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Data::default(),
            Err(e) => return Err(e).with_context(|| format!("can't read {}", path.display())),
        };
        Ok(Self { data: Mutex::new(data), home: home.to_path_buf(), bell: watch::channel(1).0 })
    }

    /// Something a page may want to know about.
    pub fn changed(&self) {
        self.bell.send_modify(|n| *n += 1);
    }
    pub fn listen(&self) -> watch::Receiver<u64> {
        self.bell.subscribe()
    }
    pub fn get(&self) -> Data {
        lock(&self.data).clone()
    }

    fn write<T>(&self, work: impl FnOnce(&mut Data) -> Result<T>) -> Result<T> {
        let mut data = lock(&self.data);
        let mut new = data.clone();
        let result = work(&mut new)?;
        // Whole or not at all, should the computer stop in between.
        let part = self.home.join("linkedin.json.new");
        write_private(&part, &serde_json::to_vec_pretty(&new)?)?;
        std::fs::rename(&part, self.home.join("linkedin.json"))?;
        *data = new;
        drop(data);
        self.changed();
        Ok(result)
    }

    pub fn accept(&self, version: i64) -> Result<()> {
        self.write(|d| {
            (d.accepted, d.accepted_at) = (version, now());
            Ok(())
        })
    }
    pub fn window(&self) -> Result<String> {
        let known = self.get().window;
        if !known.is_empty() {
            return Ok(known);
        }
        self.write(|d| {
            d.window = uuid::Uuid::new_v4().to_string();
            Ok(d.window.clone())
        })
    }
    /// Somebody else's sign-in doesn't inherit what this one allowed.
    pub fn signed_in(&self, slug: &str, name: &str) -> Result<()> {
        self.write(|d| {
            if d.slug != slug {
                d.access.clear();
            }
            (d.slug, d.name, d.signed_in) = (slug.into(), name.into(), true);
            Ok(())
        })
    }
    pub fn signed_out(&self) -> Result<()> {
        if !self.get().signed_in {
            return Ok(());
        }
        self.write(|d| {
            d.signed_in = false;
            Ok(())
        })
    }
    pub fn allow(&self, access: &str) -> Result<()> {
        if !["none", "read", "draft"].contains(&access) {
            bail!("Access can't be “{access}”");
        }
        self.write(|d| {
            d.access = access.into();
            Ok(())
        })
    }
    /// Counts a page opened for an agent, up to `most` on one day.
    pub fn count(&self, most: u32) -> Result<()> {
        let day = now() / 86_400;
        self.write(|d| {
            if d.day != day {
                (d.day, d.pages) = (day, 0);
            }
            if d.pages >= most {
                bail!("Agents have opened {most} LinkedIn pages today, which is as many as this allows. More would put the account at risk.");
            }
            d.pages += 1;
            Ok(())
        })
    }
    pub fn clear(&self) -> Result<()> {
        self.write(|d| {
            *d = Data::default();
            Ok(())
        })
    }

    pub fn add_draft(&self, draft: Draft) -> Result<()> {
        self.write(|d| {
            d.next_draft += 1;
            d.drafts.push(Draft { id: d.next_draft, made: now(), ..draft });
            Ok(())
        })
    }
    /// Keeps what the user changed.
    pub fn edit_draft(&self, id: u64, text: &str) -> Result<Draft> {
        self.write(|d| {
            let draft = d.drafts.iter_mut().find(|x| x.id == id).context("That draft is gone")?;
            draft.text = text.into();
            Ok(draft.clone())
        })
    }
    pub fn drop_draft(&self, id: u64) -> Result<()> {
        self.write(|d| {
            d.drafts.retain(|x| x.id != id);
            Ok(())
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    pub fn folder() -> PathBuf {
        std::env::temp_dir().join(format!("kd-linkedin-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn another_person_starts_closed() {
        let home = folder();
        let s = Store::open(&home).unwrap();
        s.signed_in("a", "A").unwrap();
        assert!(!s.get().may_read(), "closed until the user says otherwise");
        s.allow("draft").unwrap();
        s.signed_out().unwrap();
        s.signed_in("a", "A").unwrap();
        assert!(Store::open(&home).unwrap().get().may_read());
        s.signed_in("b", "B").unwrap();
        assert!(!s.get().may_read() && s.allow("send").is_err());
        assert_eq!(std::fs::metadata(home.join("linkedin.json")).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_day_has_only_so_many_pages() {
        let s = Store::open(&folder()).unwrap();
        s.count(2).unwrap();
        s.count(2).unwrap();
        assert!(s.count(2).is_err());
    }

    #[test]
    fn a_damaged_file_is_not_overwritten() {
        let home = folder();
        Store::open(&home).unwrap();
        std::fs::write(home.join("linkedin.json"), "{oops").unwrap();
        assert!(Store::open(&home).is_err());
        assert_eq!(std::fs::read_to_string(home.join("linkedin.json")).unwrap(), "{oops");
    }
}

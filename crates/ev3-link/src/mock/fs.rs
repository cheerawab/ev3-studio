//! In-memory file system laid out like the brick's.

use std::collections::BTreeMap;

/// The VM's working directory; relative paths in commands start here.
pub const BRICK_CWD: &str = "/home/root/lms2012/sys";

#[derive(Debug, Clone)]
enum Node {
    Dir,
    File(Vec<u8>),
}

/// Absolute, normalized paths (`/a/b`, root is `/`) mapped to folders and files.
#[derive(Debug, Clone)]
pub(crate) struct MemFs {
    nodes: BTreeMap<String, Node>,
}

/// Resolve a brick path (relative to [`BRICK_CWD`] unless absolute) to an absolute one.
pub fn resolve(path: &str) -> String {
    let mut parts: Vec<&str> = if path.starts_with('/') {
        Vec::new()
    } else {
        BRICK_CWD.split('/').filter(|s| !s.is_empty()).collect()
    };
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    format!("/{}", parts.join("/"))
}

fn parent(abs: &str) -> Option<&str> {
    if abs == "/" {
        return None;
    }
    let i = abs.rfind('/')?;
    Some(if i == 0 { "/" } else { &abs[..i] })
}

fn child_prefix(dir: &str) -> String {
    if dir == "/" {
        "/".to_string()
    } else {
        format!("{dir}/")
    }
}

impl MemFs {
    /// Folders found on a freshly booted brick (simplified).
    pub fn new_brick() -> Self {
        let mut fs = MemFs {
            nodes: BTreeMap::new(),
        };
        fs.nodes.insert("/".into(), Node::Dir);
        for d in [
            "/home",
            "/home/root",
            "/home/root/lms2012",
            "/home/root/lms2012/apps",
            "/home/root/lms2012/prjs",
            "/home/root/lms2012/prjs/BrkProg_SAVE",
            "/home/root/lms2012/prjs/BrkDL_SAVE",
            "/home/root/lms2012/sys",
            "/home/root/lms2012/sys/settings",
            "/home/root/lms2012/tools",
        ] {
            fs.nodes.insert(d.into(), Node::Dir);
        }
        fs
    }

    pub fn is_dir(&self, abs: &str) -> bool {
        matches!(self.nodes.get(abs), Some(Node::Dir))
    }

    pub fn read(&self, abs: &str) -> Option<&[u8]> {
        match self.nodes.get(abs) {
            Some(Node::File(d)) => Some(d),
            _ => None,
        }
    }

    /// `mkdir`: parent must be a folder and the name must be free.
    pub fn mkdir(&mut self, abs: &str) -> bool {
        match parent(abs) {
            Some(p) if self.is_dir(p) && !self.nodes.contains_key(abs) => {
                self.nodes.insert(abs.to_string(), Node::Dir);
                true
            }
            _ => false,
        }
    }

    /// `open(O_CREAT|O_TRUNC)`: parent must be a folder and `abs` must not be a folder.
    pub fn create_truncate(&mut self, abs: &str) -> bool {
        match parent(abs) {
            Some(p) if self.is_dir(p) && !self.is_dir(abs) => {
                self.nodes.insert(abs.to_string(), Node::File(Vec::new()));
                true
            }
            _ => false,
        }
    }

    pub fn append(&mut self, abs: &str, data: &[u8]) -> bool {
        match self.nodes.get_mut(abs) {
            Some(Node::File(d)) => {
                d.extend_from_slice(data);
                true
            }
            _ => false,
        }
    }

    pub fn write(&mut self, abs: &str, data: &[u8]) -> bool {
        self.create_truncate(abs) && self.append(abs, data)
    }

    /// `remove()`: a file, or an empty folder.
    pub fn remove(&mut self, abs: &str) -> bool {
        match self.nodes.get(abs) {
            Some(Node::File(_)) => {
                self.nodes.remove(abs);
                true
            }
            Some(Node::Dir) if abs != "/" && self.children(abs).is_empty() => {
                self.nodes.remove(abs);
                true
            }
            _ => false,
        }
    }

    /// Children of a folder: (name, file content or `None` for folders), sorted by name.
    pub fn children(&self, dir: &str) -> Vec<(String, Option<&[u8]>)> {
        let prefix = child_prefix(dir);
        self.nodes
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
            .filter(|(k, _)| k.len() > prefix.len() && !k[prefix.len()..].contains('/'))
            .map(|(k, n)| {
                let name = k[prefix.len()..].to_string();
                match n {
                    Node::Dir => (name, None),
                    Node::File(d) => (name, Some(d.as_slice())),
                }
            })
            .collect()
    }

    /// Bytes stored in files.
    pub fn used_bytes(&self) -> u64 {
        self.nodes
            .values()
            .map(|n| match n {
                Node::File(d) => d.len() as u64,
                Node::Dir => 0,
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_like_the_vm() {
        assert_eq!(
            resolve("../prjs/a/b.rbf"),
            "/home/root/lms2012/prjs/a/b.rbf"
        );
        assert_eq!(resolve("../prjs/"), "/home/root/lms2012/prjs");
        assert_eq!(resolve("./x"), "/home/root/lms2012/sys/x");
        assert_eq!(resolve("/media/card/"), "/media/card");
        assert_eq!(resolve("../../../../../.."), "/");
    }

    #[test]
    fn mkdir_remove_children() {
        let mut fs = MemFs::new_brick();
        let prjs = resolve("../prjs");
        assert!(fs.mkdir(&format!("{prjs}/p")));
        assert!(!fs.mkdir(&format!("{prjs}/p")), "exists");
        assert!(!fs.mkdir(&format!("{prjs}/x/y")), "parent missing");
        assert!(fs.write(&format!("{prjs}/p/a.rbf"), b"LEGO"));
        assert!(!fs.remove(&format!("{prjs}/p")), "not empty");
        let names: Vec<_> = fs.children(&prjs).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, vec!["BrkDL_SAVE", "BrkProg_SAVE", "p"]);
        assert!(fs.remove(&format!("{prjs}/p/a.rbf")));
        assert!(fs.remove(&format!("{prjs}/p")));
        assert!(!fs.remove("/"));
    }
}

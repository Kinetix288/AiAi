use crate::hf_importer::HfQuantEntry;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Row {
    pub id: u64,
    pub slug: String,
    pub repo: String,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Queue {
    pub rows: Vec<Row>,
    pending: std::collections::HashMap<u64, HfQuantEntry>,
    worker: bool,
    serial: u64,
}

impl Queue {
    pub fn push(&mut self, repo: String, quant: HfQuantEntry, slug: String) -> Result<bool, String> {
        if slug.is_empty() || self.rows.iter().any(|r| r.slug == slug
            && matches!(r.status.as_str(), "pending" | "active")) {
            return Err("Missing or duplicate model folder".into());
        }
        self.serial += 1;
        self.pending.insert(self.serial, quant);
        self.rows.push(Row { id: self.serial, repo, slug, status: "pending".into(), error: None });
        Ok(!std::mem::replace(&mut self.worker, true))
    }

    pub fn take(&mut self) -> Option<(Row, HfQuantEntry)> {
        let Some(row) = self.rows.iter_mut().find(|r| r.status == "pending") else {
            self.worker = false;
            return None;
        };
        row.status = "active".into();
        Some((row.clone(), self.pending.remove(&row.id)?))
    }

    pub fn finish(&mut self, id: u64, result: Result<(), String>) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.id == id) {
            row.status = match &result {
                Ok(()) => "completed",
                Err(e) if e == "Cancelled" => "cancelled",
                Err(_) => "failed",
            }.into();
            row.error = result.err();
        }
    }

    pub fn edit(&mut self, action: &str, id: u64) -> Result<(), String> {
        if action == "clear" {
            self.rows.retain(|r| r.status != "completed");
            return Ok(());
        }
        let i = self.rows.iter().position(|r| r.id == id).ok_or("Download no longer queued")?;
        match action {
            "remove" if self.rows[i].status != "active" => {
                self.pending.remove(&id);
                self.rows.remove(i);
            }
            "up" if self.rows[i].status == "pending" => {
                if let Some(prev) = self.rows[..i].iter().rposition(|r| r.status == "pending") {
                    self.rows.swap(i, prev);
                }
            }
            _ => return Err("Only pending items can be reordered. Cancel active downloads first.".into()),
        }
        Ok(())
    }
}

#[test]
fn pending_order_and_single_worker() {
    let mut queue = Queue::default();
    for slug in ["first", "second", "third", "fourth"] {
        let quant: HfQuantEntry = serde_json::from_value(serde_json::json!({
            "id":slug,"display_name":slug,"quant_label":"Q4","total_bytes":1,"shard_count":1,
            "expected_shards":1,"vram_fit":"comfortable","vram_fit_label":"fits",
            "shards":[],"suggested_slug":slug
        })).unwrap();
        assert_eq!(queue.push("org/repo".into(),quant,slug.into()).unwrap(),slug=="first");
    }
    assert_eq!(queue.take().unwrap().0.id, 1);
    assert!(queue.edit("remove",1).is_err());
    queue.edit("up",3).unwrap();
    queue.edit("remove",4).unwrap();
    queue.finish(1,Ok(()));
    queue.edit("clear",0).unwrap();
    assert_eq!(queue.take().unwrap().0.id, 3);
    queue.finish(3,Err("failed".into()));
    assert_eq!(queue.take().unwrap().0.id, 2);
    queue.finish(2,Ok(()));
    assert!(queue.take().is_none());
    assert!(!queue.worker);
}

//! Engine wrappers for custom group channel CRUD (`channels.json` + matching room metadata).

use super::super::channels::ChannelDef;
use super::super::chat::persist_room_everywhere;
use super::super::host::Host;
use super::Engine;

impl Engine {
    /// Creates a new custom group channel (`ch-<slug>`), saves `channels.json`, and initializes its room.
    pub fn create_channel(
        &mut self,
        host: &mut dyn Host,
        name: &str,
        topic: &str,
        floor: Option<String>,
        members: Vec<String>,
    ) -> Result<ChannelDef, String> {
        self.running()?;
        let now = host.now_ms().max(0) as u64;
        let ch = self.channels.create_channel(name, topic, floor.clone(), members, now)?;
        self.channels.save(&self.root).map_err(|e| format!("channels.json could not be saved: {e}"))?;
        if let Some(company) = self.state.as_ref().map(|s| s.company.clone()) {
            let room = self.ensure_room_mut(&company, &ch.id, floor.as_deref());
            room.title = format!("#{}", ch.name);
            let snapshot = room.clone();
            persist_room_everywhere(&self.root, &company, &snapshot, None);
        }
        self.changed();
        Ok(ch)
    }

    /// Updates a custom channel's member list and persists `channels.json`.
    pub fn update_channel_members(&mut self, _host: &mut dyn Host, id: &str, members: Vec<String>) -> Result<ChannelDef, String> {
        self.running()?;
        let ch = self.channels.update_members(id, members)?;
        self.channels.save(&self.root).map_err(|e| format!("channels.json could not be saved: {e}"))?;
        self.changed();
        Ok(ch)
    }

    /// Renames a custom channel (and optional topic) and syncs its room display title.
    pub fn rename_channel(&mut self, _host: &mut dyn Host, id: &str, name: &str, topic: Option<&str>) -> Result<ChannelDef, String> {
        self.running()?;
        let ch = self.channels.rename_channel(id, name, topic)?;
        self.channels.save(&self.root).map_err(|e| format!("channels.json could not be saved: {e}"))?;
        if let Some(company) = self.state.as_ref().map(|s| s.company.clone())
            && let Some(room) = self.rooms.get_mut(id)
        {
            room.title = format!("#{}", ch.name);
            let snapshot = room.clone();
            persist_room_everywhere(&self.root, &company, &snapshot, None);
        }
        self.changed();
        Ok(ch)
    }

    /// Archives or unarchives a custom channel.
    pub fn archive_channel(&mut self, _host: &mut dyn Host, id: &str, archived: bool) -> Result<ChannelDef, String> {
        self.running()?;
        let ch = self.channels.archive_channel(id, archived)?;
        self.channels.save(&self.root).map_err(|e| format!("channels.json could not be saved: {e}"))?;
        self.changed();
        Ok(ch)
    }

    /// Permanently deletes a custom channel from `channels.json`.
    pub fn delete_channel(&mut self, _host: &mut dyn Host, id: &str) -> Result<bool, String> {
        self.running()?;
        let removed = self.channels.delete_channel(id);
        if removed {
            self.channels.save(&self.root).map_err(|e| format!("channels.json could not be saved: {e}"))?;
            self.changed();
        }
        Ok(removed)
    }
}

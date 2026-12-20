//! PingBanners for Ember: a banner in Discord's top right corner when someone
//! pings or DMs you, naming the server and channel it came from, with the
//! sender's picture and a preview. A left click jumps to the message, a right
//! click or the `×` closes it.
//!
//! Ported from the Vencord userplugin at github.com/Nunny26/PingBanners. It
//! reads servers, channels, roles and mute settings from Discord's own cache,
//! and draws through Ember's banners.

use std::{
   cell::RefCell,
   collections::VecDeque,
};

use sunbird::plugin::{
   gateway::{
      Filter,
      Payload,
      Subscription,
      subscribe,
   },
   host::{
      current_user,
      local_offset,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   settings::{
      self,
      Kind,
      Spec,
      SwitchSpec,
   },
   stores::{
      Cell,
      sql,
   },
   ui::{
      Banner,
      BannerCorner,
      PictureShape,
      current_place,
      show_banner,
   },
};
use sunbird_sdk::Event;

/// `@silent` messages.
const SUPPRESS_NOTIFICATIONS: u64 = 1 << 12;
const VOICE_MESSAGE: u64 = 1 << 13;
/// Default, reply, slash command, context menu command and its reply.
const CHAT_TYPES: [u64; 5] = [0, 19, 20, 21, 23];
const REPLY: u64 = 19;
const MAX_SEEN: usize = 250;
const MAX_LABEL: usize = 60;
const MAX_PREVIEW: usize = 160;

const GOLD: u32 = 0xF0_B2_32;
const BLURPLE: u32 = 0x58_65_F2;
const PURPLE: u32 = 0x9B_59_B6;
const RED: u32 = 0xF2_3F_43;

const NOT_MUTED: &str = "strftime('%Y-%m-%dT%H:%M:%S', 'now')";

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
   MessageCreate,
}

thread_local! {
   static HOOKS: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
   static SEEN: RefCell<VecDeque<u64>> = const { RefCell::new(VecDeque::new()) };
}

struct Options {
   seconds:         u32,
   ignore_current:  bool,
   respect_muted:   bool,
   show_dms:        bool,
   show_mentions:   bool,
   show_roles:      bool,
   show_everyone:   bool,
}

fn switch(key: &str, title: &str, description: &str, default: bool) -> Spec {
   Spec {
      key:         key.to_owned(),
      title:       title.to_owned(),
      description: Some(description.to_owned()),
      kind:        Kind::Switch(SwitchSpec {
         default,
         holds: None,
      }),
   }
}

fn define_settings() {
   settings::define(&[
      Spec {
         key:         "duration".to_owned(),
         title:       "Duration (seconds)".to_owned(),
         description: Some("How long a banner stays, from 1 to 60".to_owned()),
         kind:        Kind::Number(5.0),
      },
      switch(
         "ignoreCurrentChannel",
         "Ignore the open channel",
         "No banners for the channel you are looking at",
         true,
      ),
      switch(
         "respectMuted",
         "Respect mutes",
         "Follow Discord's server, category, channel and DM mutes, @silent, and @everyone and \
          role suppression",
         true,
      ),
      switch("showDMs", "Direct messages", "Banners for DMs and group DMs", true),
      switch(
         "showMentions",
         "Mentions",
         "Banners for @you mentions and replies that ping you",
         true,
      ),
      switch(
         "showRoleMentions",
         "Role mentions",
         "Banners for mentions of a role you have",
         true,
      ),
      switch(
         "showEveryone",
         "@everyone and @here",
         "Banners for @everyone and @here",
         false,
      ),
      Spec {
         key:         "test".to_owned(),
         title:       "Show a test banner".to_owned(),
         description: None,
         kind:        Kind::Button(None),
      },
   ]);
}

fn flag(key: &str, default: bool) -> bool {
   match settings::get(key) {
      settings::Value::Switch(on) => on,
      _ => default,
   }
}

impl Options {
   fn load() -> Self {
      let seconds = match settings::get("duration") {
         settings::Value::Number(seconds) if seconds.is_finite() => seconds,
         _ => 5.0,
      };
      Self {
         #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
         seconds:        seconds.round().clamp(1.0, 60.0) as u32,
         ignore_current: flag("ignoreCurrentChannel", true),
         respect_muted:  flag("respectMuted", true),
         show_dms:       flag("showDMs", true),
         show_mentions:  flag("showMentions", true),
         show_roles:     flag("showRoleMentions", true),
         show_everyone:  flag("showEveryone", false),
      }
   }
}

/// Text without control and direction characters, on one line, cut to `max`
/// characters.
fn clean(text: &str, max: usize) -> String {
   let mut out = String::new();
   let mut space = false;
   for c in text.chars() {
      let unsafe_char = c.is_control()
         || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
      if unsafe_char || c.is_whitespace() {
         space = !out.is_empty();
         continue;
      }
      if space {
         out.push(' ');
         space = false;
      }
      out.push(c);
   }
   if out.chars().count() > max {
      out = out.chars().take(max.saturating_sub(1)).collect::<String>();
      out.push('…');
   }
   out
}

fn key(id: u64) -> String {
   format!("{id:020}")
}

fn cell_text(cell: Option<&Cell>) -> Option<String> {
   match cell? {
      Cell::Text(text) => Some(text.clone()),
      Cell::Integer(number) => Some(number.to_string()),
      _ => None,
   }
}

fn cell_int(cell: Option<&Cell>) -> Option<i64> {
   match cell? {
      Cell::Integer(number) => Some(*number),
      Cell::Text(text) => text.parse().ok(),
      Cell::Real(real) if real.is_finite() => {
         #[expect(clippy::cast_possible_truncation, reason = "whole numbers from SQLite")]
         Some(*real as i64)
      },
      _ => None,
   }
}

/// The first row of `query`, or none when it fails or finds nothing.
async fn row(query: &str, args: Vec<String>) -> Option<Vec<Cell>> {
   match sql(query.to_owned(), args).await {
      Ok(rows) => rows.rows.into_iter().next(),
      Err(err) => {
         write(Level::Warn, &format!("reading Discord's cache: {err}"));
         None
      },
   }
}

async fn column(query: &str, args: Vec<String>) -> Vec<String> {
   match sql(query.to_owned(), args).await {
      Ok(rows) => rows.rows.iter().filter_map(|row| cell_text(row.first())).collect(),
      Err(err) => {
         write(Level::Warn, &format!("reading Discord's cache: {err}"));
         Vec::new()
      },
   }
}

struct Channel {
   kind:   i64,
   name:   Option<String>,
   parent: Option<String>,
}

async fn channel(guild: Option<u64>, id: u64) -> Option<Channel> {
   let row = row(
      "SELECT json_extract(CAST(v AS TEXT), '$.type'), json_extract(CAST(v AS TEXT), '$.name'), \
       CAST(json_extract(CAST(v AS TEXT), '$.parent_id') AS TEXT) FROM channels WHERE k = ?",
      vec![format!("{}:{}", key(guild.unwrap_or(0)), key(id))],
   )
   .await?;
   Some(Channel {
      kind:   cell_int(row.first()).unwrap_or(0),
      name:   cell_text(row.get(1)),
      parent: cell_text(row.get(2)),
   })
}

/// Whether Discord's settings mute the server or DM list, the channel or its
/// category, and whether they hold back @everyone and role mentions.
struct Mutes {
   muted:              bool,
   suppress_everyone:  bool,
   suppress_roles:     bool,
}

async fn mutes(guild: Option<u64>, channel: u64, parent: Option<&str>) -> Mutes {
   let query = format!(
      "SELECT (json_extract(CAST(v AS TEXT), '$.muted') = 1 AND \
       coalesce(json_extract(CAST(v AS TEXT), '$.mute_config.end_time'), '9') > {NOT_MUTED}), \
       (SELECT count(*) FROM json_each(json_extract(CAST(v AS TEXT), '$.channel_overrides')) o \
       WHERE CAST(json_extract(o.value, '$.channel_id') AS TEXT) IN (?2, ?3) AND \
       json_extract(o.value, '$.muted') = 1 AND coalesce(json_extract(o.value, \
       '$.mute_config.end_time'), '9') > {NOT_MUTED}), json_extract(CAST(v AS TEXT), \
       '$.suppress_everyone'), json_extract(CAST(v AS TEXT), '$.suppress_roles') FROM \
       user_guild_settings WHERE k = ?1"
   );
   let row = row(&query, vec![
      key(guild.unwrap_or(0)),
      channel.to_string(),
      parent.unwrap_or("-").to_owned(),
   ])
   .await
   .unwrap_or_default();
   let on = |at: usize| cell_int(row.get(at)).is_some_and(|value| value != 0);
   Mutes {
      // Muting the server only counts there; a DM's own mute is an override.
      muted:             (guild.is_some() && on(0)) || on(1),
      suppress_everyone: on(2),
      suppress_roles:    on(3),
   }
}

async fn blocked(user: u64) -> bool {
   row(
      "SELECT 1 FROM relationships WHERE k = ? AND json_extract(CAST(v AS TEXT), '$.type') = 2",
      vec![key(user)],
   )
   .await
   .is_some()
}

/// The first of `mentioned` roles you have, with its name and colour.
async fn matched_role(guild: u64, me: u64, mentioned: &[String]) -> Option<(String, u32)> {
   if mentioned.is_empty() {
      return None;
   }
   let mine = column(
      "SELECT CAST(r.value AS TEXT) FROM members m, json_each(json_extract(CAST(m.v AS TEXT), \
       '$.roles')) r WHERE m.k = ?",
      vec![format!("{}:{}", key(guild), key(me))],
   )
   .await;
   let role = mentioned.iter().find(|role| mine.contains(role))?;
   let found = row(
      "SELECT json_extract(r.value, '$.name'), json_extract(r.value, '$.color') FROM guilds g, \
       json_each(json_extract(CAST(g.v AS TEXT), '$.roles')) r WHERE g.k = ?1 AND \
       CAST(json_extract(r.value, '$.id') AS TEXT) = ?2",
      vec![key(guild), role.clone()],
   )
   .await;
   let name = found
      .as_ref()
      .and_then(|row| cell_text(row.first()))
      .map(|name| clean(&name, 40))
      .filter(|name| !name.is_empty())
      .unwrap_or_else(|| "role".to_owned());
   let color = found
      .as_ref()
      .and_then(|row| cell_int(row.get(1)))
      .and_then(|color| u32::try_from(color).ok())
      .filter(|&color| color != 0)
      .unwrap_or(PURPLE);
   Some((name, color))
}

async fn role_name(guild: Option<u64>, role: &str) -> String {
   let Some(guild) = guild else {
      return "role".to_owned();
   };
   let name = row(
      "SELECT json_extract(r.value, '$.name') FROM guilds g, json_each(json_extract(CAST(g.v AS \
       TEXT), '$.roles')) r WHERE g.k = ?1 AND CAST(json_extract(r.value, '$.id') AS TEXT) = ?2",
      vec![key(guild), role.to_owned()],
   )
   .await
   .and_then(|row| cell_text(row.first()));
   name.map(|name| clean(&name, 40))
      .filter(|name| !name.is_empty())
      .unwrap_or_else(|| "role".to_owned())
}

async fn channel_name(id: &str) -> String {
   let name = row(
      "SELECT json_extract(CAST(v AS TEXT), '$.name') FROM channels WHERE substr(k, -20) = ?",
      vec![format!("{:0>20}", id)],
   )
   .await
   .and_then(|row| cell_text(row.first()));
   name.map(|name| clean(&name, 40))
      .filter(|name| !name.is_empty())
      .unwrap_or_else(|| "channel".to_owned())
}

fn text(value: Option<Value>) -> Option<String> {
   value?.text()
}

/// The name a user goes by in `mentions`, nickname first.
fn mention_name(mentions: &[Value], id: &str) -> String {
   for user in mentions {
      if user.get("id").and_then(|id| id.text()).as_deref() != Some(id) {
         continue;
      }
      let nick = user.get("member").and_then(|member| text(member.get("nick")));
      let name = nick
         .or_else(|| text(user.get("global_name")))
         .or_else(|| text(user.get("username")));
      if let Some(name) = name.map(|name| clean(&name, 40)).filter(|name| !name.is_empty()) {
         return name;
      }
   }
   "user".to_owned()
}

fn digits(text: &str) -> bool {
   !text.is_empty() && text.len() <= 22 && text.bytes().all(|b| b.is_ascii_digit())
}

/// `HH:MM` in local time for a `<t:seconds>` stamp.
fn local_time(seconds: u64) -> Option<String> {
   let at = seconds.checked_mul(1000)?;
   let offset = i64::from(local_offset(at).unwrap_or(0));
   let local = i64::try_from(seconds).ok()?.checked_add(offset)?;
   let minutes = local.rem_euclid(86_400) / 60;
   Some(format!("{:02}:{:02}", minutes / 60, minutes % 60))
}

/// Discord's markup for mentions, channels, emojis and times as readable text.
async fn readable(content: &str, guild: Option<u64>, mentions: &[Value]) -> String {
   let mut out = String::new();
   let mut rest = content;
   while let Some(start) = rest.find('<') {
      out.push_str(&rest[..start]);
      let tail = &rest[start..];
      let Some(end) = tail.find('>') else {
         out.push_str(tail);
         rest = "";
         break;
      };
      let inner = &tail[1..end];
      let replaced = if let Some(role) = inner.strip_prefix("@&").filter(|id| digits(id)) {
         Some(format!("@{}", role_name(guild, role).await))
      } else if let Some(user) = inner
         .strip_prefix("@!")
         .or_else(|| inner.strip_prefix('@'))
         .filter(|id| digits(id))
      {
         Some(format!("@{}", mention_name(mentions, user)))
      } else if let Some(id) = inner.strip_prefix('#').filter(|id| digits(id)) {
         Some(format!("#{}", channel_name(id).await))
      } else if let Some(stamp) = inner.strip_prefix("t:") {
         let seconds = stamp.split(':').next().unwrap_or_default();
         seconds.parse().ok().and_then(local_time)
      } else {
         let emoji = inner.strip_prefix("a:").or_else(|| inner.strip_prefix(':'));
         emoji.and_then(|emoji| {
            let (name, id) = emoji.rsplit_once(':')?;
            (digits(id) && !name.is_empty()).then(|| format!(":{name}:"))
         })
      };
      match replaced {
         Some(replaced) => out.push_str(&replaced),
         None => out.push_str(&tail[..=end]),
      }
      rest = &tail[end + 1..];
   }
   out.push_str(rest);
   out
}

/// Like the original: the text, then what else the message carries.
async fn preview(message: &Value, guild: Option<u64>) -> String {
   let mentions = message.get("mentions").map(|list| list.items()).unwrap_or_default();
   let content = text(message.get("content")).unwrap_or_default();
   let content: String = content.chars().take(2000).collect();
   let mut parts = Vec::new();
   let body = clean(&readable(content.trim(), guild, &mentions).await, MAX_PREVIEW);
   if !body.is_empty() {
      parts.push(body);
   }
   let attachments = message.get("attachments").map(|list| list.items()).unwrap_or_default();
   if !attachments.is_empty() {
      let voice = attachments.iter().any(|attachment| {
         attachment
            .get("flags")
            .and_then(|flags| flags.unsigned())
            .is_some_and(|flags| flags & VOICE_MESSAGE != 0)
      });
      parts.push(match attachments.len() {
         _ if voice => "[Voice Message]".to_owned(),
         1 => "[Attachment]".to_owned(),
         count => format!("[{count} Attachments]"),
      });
   }
   let stickers = message
      .get("sticker_items")
      .or_else(|| message.get("stickers"))
      .map(|list| list.items())
      .unwrap_or_default();
   if let Some(sticker) = stickers.first() {
      let name = text(sticker.get("name")).map(|name| clean(&name, 40)).unwrap_or_default();
      parts.push(if name.is_empty() {
         "[Sticker]".to_owned()
      } else {
         format!("[Sticker: {name}]")
      });
   }
   if let Some(poll) = message.get("poll") {
      let question = poll
         .get("question")
         .and_then(|question| text(question.get("text")))
         .map(|question| clean(&question, 80))
         .unwrap_or_default();
      parts.push(if question.is_empty() {
         "[Poll]".to_owned()
      } else {
         format!("[Poll: {question}]")
      });
   }
   let snapshots = message
      .get("message_snapshots")
      .map(|list| list.items())
      .unwrap_or_default();
   if let Some(snapshot) = snapshots.first() {
      let forwarded = snapshot
         .get("message")
         .and_then(|inner| text(inner.get("content")))
         .map(|text| clean(&text, 120))
         .unwrap_or_default();
      parts.push(if forwarded.is_empty() {
         "[Forwarded Message]".to_owned()
      } else {
         format!("[Forwarded] {forwarded}")
      });
   }
   if parts.is_empty() {
      let embeds = message.get("embeds").map(|list| list.items()).unwrap_or_default();
      if let Some(embed) = embeds.first() {
         let summary = text(embed.get("title"))
            .or_else(|| text(embed.get("description")))
            .map(|text| clean(&text, 120))
            .unwrap_or_default();
         parts.push(if summary.is_empty() {
            "[Embed]".to_owned()
         } else {
            format!("[Embed] {summary}")
         });
      }
   }
   if parts.is_empty() {
      return "[Message]".to_owned();
   }
   clean(&parts.join(" "), MAX_PREVIEW)
}

/// The sender's server picture, else their own, else Discord's default for
/// them, all on Discord's CDN.
fn avatar(author: &Value, member: Option<&Value>, guild: Option<u64>) -> Option<String> {
   let id = author.get("id")?.unsigned()?;
   let hash_ok = |hash: &String| {
      !hash.is_empty() && hash.len() <= 40 && hash.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
   };
   if let (Some(guild), Some(hash)) = (
      guild,
      member.and_then(|member| text(member.get("avatar"))).filter(hash_ok),
   ) {
      return Some(format!(
         "https://cdn.discordapp.com/guilds/{guild}/users/{id}/avatars/{hash}.png?size=64"
      ));
   }
   if let Some(hash) = text(author.get("avatar")).filter(hash_ok) {
      return Some(format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png?size=64"));
   }
   let discriminator = text(author.get("discriminator"))
      .and_then(|tag| tag.parse::<u64>().ok())
      .unwrap_or(0);
   let index = if discriminator == 0 {
      (id >> 22) % 6
   } else {
      discriminator % 5
   };
   Some(format!("https://cdn.discordapp.com/embed/avatars/{index}.png"))
}

fn display_name(author: &Value, member: Option<&Value>) -> String {
   member
      .and_then(|member| text(member.get("nick")))
      .or_else(|| text(author.get("global_name")))
      .or_else(|| text(author.get("username")))
      .map(|name| clean(&name, MAX_LABEL))
      .filter(|name| !name.is_empty())
      .unwrap_or_else(|| "Unknown User".to_owned())
}

/// Each message once, however many times the gateway sends it.
fn first_sighting(id: u64) -> bool {
   SEEN.with_borrow_mut(|seen| {
      if seen.contains(&id) {
         return false;
      }
      seen.push_back(id);
      if seen.len() > MAX_SEEN {
         seen.pop_front();
      }
      true
   })
}

#[expect(clippy::too_many_lines, reason = "one pass over the message, as the original")]
async fn on_message(message: &Value) {
   let Some(me) = current_user() else {
      return;
   };
   let (Some(id), Some(channel_id), Some(author)) = (
      message.get("id").and_then(|id| id.unsigned()),
      message.get("channel_id").and_then(|id| id.unsigned()),
      message.get("author"),
   ) else {
      return;
   };
   let Some(author_id) = author.get("id").and_then(|id| id.unsigned()) else {
      return;
   };
   if author_id == me || !first_sighting(id) {
      return;
   }
   let options = Options::load();
   let guild = message.get("guild_id").and_then(|id| id.unsigned());
   let kind = message.get("type").and_then(|kind| kind.unsigned()).unwrap_or(0);
   let mentions_me = message
      .get("mentions")
      .map(|list| list.items())
      .unwrap_or_default()
      .iter()
      .any(|user| user.get("id").and_then(|id| id.unsigned()) == Some(me));
   if !CHAT_TYPES.contains(&kind) && !mentions_me {
      return;
   }
   if options.ignore_current && current_place().channel == Some(channel_id) {
      return;
   }
   if blocked(author_id).await {
      return;
   }
   let channel = channel(guild, channel_id).await;
   let parent = channel.as_ref().and_then(|channel| channel.parent.clone());
   let mutes = if options.respect_muted {
      let flags = message.get("flags").and_then(|flags| flags.unsigned()).unwrap_or(0);
      if flags & SUPPRESS_NOTIFICATIONS != 0 {
         return;
      }
      let mutes = mutes(guild, channel_id, parent.as_deref()).await;
      if mutes.muted {
         return;
      }
      Some(mutes)
   } else {
      None
   };

   // What kind of ping it is: its label and colour.
   let ping: Option<(String, u32)> = if let Some(guild) = guild {
      let mut ping = None;
      if options.show_mentions && mentions_me {
         let label = if kind == REPLY { "Reply" } else { "Mention" };
         ping = Some((label.to_owned(), GOLD));
      }
      if ping.is_none()
         && options.show_roles
         && !mutes.as_ref().is_some_and(|mutes| mutes.suppress_roles)
      {
         let mentioned: Vec<String> = message
            .get("mention_roles")
            .map(|list| list.items())
            .unwrap_or_default()
            .iter()
            .filter_map(Value::text)
            .collect();
         if let Some((name, color)) = matched_role(guild, me, &mentioned).await {
            ping = Some((format!("@{name}"), color));
         }
      }
      let everyone = message
         .get("mention_everyone")
         .and_then(|everyone| everyone.boolean())
         == Some(true);
      if ping.is_none()
         && options.show_everyone
         && everyone
         && !mutes.as_ref().is_some_and(|mutes| mutes.suppress_everyone)
      {
         let content = text(message.get("content")).unwrap_or_default();
         let label = if content.contains("@here") && !content.contains("@everyone") {
            "@here"
         } else {
            "@everyone"
         };
         ping = Some((label.to_owned(), RED));
      }
      ping
   } else if options.show_dms {
      let group = channel.as_ref().is_some_and(|channel| channel.kind == 3);
      Some((if group { "Group DM" } else { "DM" }.to_owned(), BLURPLE))
   } else if options.show_mentions && mentions_me {
      Some(("Mention".to_owned(), GOLD))
   } else {
      None
   };
   let Some((label, accent)) = ping else {
      return;
   };

   let member = message.get("member");
   let source = match guild {
      Some(guild) => {
         let server = row(
            "SELECT json_extract(CAST(v AS TEXT), '$.properties.name') FROM guilds WHERE k = ?",
            vec![key(guild)],
         )
         .await
         .and_then(|row| cell_text(row.first()))
         .map(|name| clean(&name, MAX_LABEL))
         .filter(|name| !name.is_empty())
         .unwrap_or_else(|| "Server".to_owned());
         // Threads and channels Discord never cached have no name to show.
         let channel = channel
            .as_ref()
            .and_then(|channel| channel.name.as_deref())
            .map(|name| clean(name, MAX_LABEL))
            .filter(|name| !name.is_empty());
         match channel {
            Some(channel) => format!("{server} › #{channel}"),
            None => server,
         }
      },
      None => {
         let group = channel
            .as_ref()
            .filter(|channel| channel.kind == 3)
            .map(|channel| {
               channel
                  .name
                  .as_deref()
                  .map(|name| clean(name, MAX_LABEL))
                  .filter(|name| !name.is_empty())
                  .unwrap_or_else(|| "Group DM".to_owned())
            });
         group.unwrap_or_else(|| "Direct Message".to_owned())
      },
   };
   let title = if label == "DM" || label == "Group DM" || label == "Mention" {
      source
   } else {
      format!("{source} · {label}")
   };
   let body = format!(
      "{}: {}",
      display_name(&author, member.as_ref()),
      preview(message, guild).await
   );
   let place = guild.map_or_else(|| "@me".to_owned(), |guild| guild.to_string());
   show_banner(&Banner {
      title,
      body: Some(body),
      picture: avatar(&author, member.as_ref(), guild),
      shape: PictureShape::Circle,
      accent: Some(accent),
      seconds: Some(options.seconds),
      link: Some(format!("discord://-/channels/{place}/{channel_id}/{id}")),
      corner: BannerCorner::TopRight,
   });
}

async fn test_banner() {
   let options = Options::load();
   let picture = match current_user() {
      Some(me) => {
         row(
            "SELECT json_extract(CAST(v AS TEXT), '$.avatar') FROM users WHERE k = ?",
            vec![key(me)],
         )
         .await
         .and_then(|row| cell_text(row.first()))
         .filter(|hash| hash.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
         .map(|hash| format!("https://cdn.discordapp.com/avatars/{me}/{hash}.png?size=64"))
      },
      None => None,
   };
   show_banner(&Banner {
      title: "Ember › #general · Mention".to_owned(),
      body: Some(
         "PingBanners: this is what a ping looks like. A real one jumps to the message when clicked; right-click closes it."
            .to_owned(),
      ),
      picture,
      shape: PictureShape::Circle,
      accent: Some(GOLD),
      seconds: Some(options.seconds),
      link: None,
      corner: BannerCorner::TopRight,
   });
}

struct PingBanners;

#[sunbird_sdk::plugin(
   grants: [gateway],
   description: "Shows a banner in the top right when you are pinged or DMed, naming the server and channel, with a click to jump to the message",
   version: "1.0.1",
   author: "Nunny26",
   tags: Hook,
)]
impl Plugin for PingBanners {
   async fn init() -> Result<(), String> {
      define_settings();
      let all = Filter {
         channel: None,
         guild:   None,
         author:  None,
      };
      let hook = subscribe(Hook::MessageCreate.into(), Event::MessageCreate.name(), all)
         .map_err(|err| format!("MESSAGE_CREATE: {err:?}"))?;
      HOOKS.set(vec![hook]);
      Ok(())
   }

   async fn setting_pressed(key: String) {
      if key == "test" {
         test_banner().await;
      }
   }

   async fn gateway_event(_tag: Hook, payload: &Payload) {
      if payload.event() == Event::MessageCreate.name() {
         on_message(&payload.json()).await;
      }
   }
}

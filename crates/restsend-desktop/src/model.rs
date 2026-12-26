//! Domain model and pure state transitions for the desktop client.
//!
//! Nothing in this module depends on CPUI or the network. The UI calls these
//! transitions while handling clicks, and tests exercise them directly.

use std::path::PathBuf;

use crate::i18n::Lang;

/// A piece of text that carries both UI languages. Real message content uses
/// [`L::same`]; only the built-in demo content differs per language.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct L {
    pub zh: String,
    pub en: String,
}

impl L {
    pub fn new(zh: impl Into<String>, en: impl Into<String>) -> Self {
        Self {
            zh: zh.into(),
            en: en.into(),
        }
    }

    pub fn same(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            zh: text.clone(),
            en: text,
        }
    }

    pub fn get(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh => &self.zh,
            Lang::En => &self.en,
        }
    }
}

/// Builds a bilingual literal.
pub fn l(zh: &str, en: &str) -> L {
    L::new(zh, en)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
}

impl ThemeMode {
    pub fn toggled(self) -> Self {
        match self {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    pub fn from_code(code: &str) -> Self {
        if code == "dark" {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Unread,
    Needs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelTab {
    Context,
    Artifacts,
    Activity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hue {
    Forest,
    Clay,
    Ocean,
    Plum,
    Sand,
    Mint,
}

impl Hue {
    pub fn from_seed(seed: &str) -> Self {
        const ALL: [Hue; 6] = [
            Hue::Forest,
            Hue::Clay,
            Hue::Ocean,
            Hue::Plum,
            Hue::Sand,
            Hue::Mint,
        ];
        let sum = seed
            .bytes()
            .fold(0u32, |acc, b| acc.wrapping_add(u32::from(b)));
        ALL[(sum as usize) % ALL.len()]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Avatar {
    Initials { initials: L, hue: Hue },
    Group { members: Vec<MemberAvatar> },
    Agent,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MemberAvatar {
    pub initials: L,
    pub hue: Hue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatKind {
    Group,
    Direct,
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sender {
    Me,
    Them,
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageStatus {
    Sending,
    Sent,
    Read,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionKind {
    Like,
    Love,
    Star,
    Check,
    Smile,
    Eye,
}

impl ReactionKind {
    pub const ALL: [ReactionKind; 6] = [
        ReactionKind::Like,
        ReactionKind::Love,
        ReactionKind::Star,
        ReactionKind::Check,
        ReactionKind::Smile,
        ReactionKind::Eye,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ReactionKind::Like => "like",
            ReactionKind::Love => "love",
            ReactionKind::Star => "star",
            ReactionKind::Check => "check",
            ReactionKind::Smile => "smile",
            ReactionKind::Eye => "eye",
        }
    }

    #[cfg(test)]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (ReactionKind::Like, Lang::Zh) => "赞",
            (ReactionKind::Like, Lang::En) => "Like",
            (ReactionKind::Love, Lang::Zh) => "喜欢",
            (ReactionKind::Love, Lang::En) => "Love",
            (ReactionKind::Star, Lang::Zh) => "有启发",
            (ReactionKind::Star, Lang::En) => "Insight",
            (ReactionKind::Check, Lang::Zh) => "收到",
            (ReactionKind::Check, Lang::En) => "Got it",
            (ReactionKind::Smile, Lang::Zh) => "开心",
            (ReactionKind::Smile, Lang::En) => "Fun",
            (ReactionKind::Eye, Lang::Zh) => "在看",
            (ReactionKind::Eye, Lang::En) => "Watching",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub kind: ReactionKind,
    pub count: u32,
    pub mine: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub sender: L,
    pub text: L,
    /// Chat id of the quoted message, when known. Used by live RestSend replies.
    pub reply_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalState {
    Pending,
    Approved,
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileGlyph {
    Green,
    Violet,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArtifactCard {
    pub name: L,
    pub meta: L,
    pub glyph: FileGlyph,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunCard {
    pub title: L,
    pub summary: L,
    pub chips: Vec<L>,
    pub artifact: Option<ArtifactCard>,
    pub stat: L,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApprovalCard {
    pub action: L,
    pub scope: L,
    pub state: ApprovalState,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImageSource {
    DemoLanding,
    File(PathBuf),
    /// A remote attachment that can be fetched through the core client.
    Remote(String),
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImageCard {
    pub caption: L,
    pub source: ImageSource,
}

#[derive(Clone, Debug, PartialEq)]
pub enum VoiceSource {
    Demo,
    File(PathBuf),
    Remote { url: String, is_private: bool },
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoiceCard {
    pub duration_secs: u32,
    pub waveform: Vec<f32>,
    pub source: VoiceSource,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FileSource {
    Local(PathBuf),
    Remote { url: String, is_private: bool },
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileCard {
    pub name: L,
    pub size: L,
    pub source: FileSource,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MessageKind {
    Text { text: L },
    Markdown { text: L },
    BotCard(BotCard),
    Run(RunCard),
    Approval(ApprovalCard),
    Image(ImageCard),
    File(FileCard),
    Voice(VoiceCard),
    Recalled,
    Divider { label: L },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotCardTemplate {
    Neutral,
    Blue,
    Green,
    Orange,
    Red,
    Teal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCardField {
    pub label: L,
    pub value: L,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCardAction {
    pub id: String,
    pub label: L,
    pub style: String,
    pub action_type: String,
    pub url: Option<String>,
    pub value: Option<String>,
    pub confirm: Option<L>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCard {
    pub title: L,
    pub subtitle: Option<L>,
    pub markdown: L,
    pub template: BotCardTemplate,
    pub fields: Vec<BotCardField>,
    pub actions: Vec<BotCardAction>,
    pub footer: Option<L>,
    pub bot_id: Option<String>,
    /// Resolved action result, e.g. "Approve · Alice"; disables actions.
    pub resolved: Option<L>,
}

impl BotCard {
    pub fn is_resolved(&self) -> bool {
        self.resolved.is_some()
    }

    pub fn action(&self, id: &str) -> Option<&BotCardAction> {
        self.actions.iter().find(|action| action.id == id)
    }

    pub fn mark_resolved(&mut self, action_id: &str, note: impl Into<String>) {
        if let Some(action) = self.action(action_id) {
            let label = action.label.clone();
            let note = note.into();
            self.resolved = Some(if note.trim().is_empty() {
                label
            } else {
                L::new(
                    format!("{} · {}", label.zh, note),
                    format!("{} · {}", label.en, note),
                )
            });
        } else if self.resolved.is_none() {
            self.resolved = Some(L::same(note.into()));
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: String,
    pub from: Sender,
    pub sender: Option<L>,
    pub hue: Hue,
    pub time: String,
    pub kind: MessageKind,
    pub reactions: Vec<Reaction>,
    pub quote: Option<Quote>,
    pub status: Option<MessageStatus>,
}

impl Message {
    pub fn divider(id: impl Into<String>, label: L) -> Self {
        Self {
            id: id.into(),
            from: Sender::Them,
            sender: None,
            hue: Hue::Ocean,
            time: String::new(),
            kind: MessageKind::Divider { label },
            reactions: Vec::new(),
            quote: None,
            status: None,
        }
    }

    pub fn is_recalled(&self) -> bool {
        matches!(self.kind, MessageKind::Recalled)
    }

    pub fn is_divider(&self) -> bool {
        matches!(self.kind, MessageKind::Divider { .. })
    }

    /// Plain text used for quoting, copying and conversation previews.
    pub fn plain_text(&self, lang: Lang) -> Option<String> {
        match &self.kind {
            MessageKind::Text { text } => Some(text.get(lang).to_string()),
            MessageKind::Markdown { text } => Some(text.get(lang).to_string()),
            MessageKind::BotCard(card) => Some(card.title.get(lang).to_string()),
            MessageKind::Image(card) => Some(card.caption.get(lang).to_string()),
            MessageKind::File(card) => Some(card.name.get(lang).to_string()),
            _ => None,
        }
    }

    pub fn sender_name(&self, lang: Lang) -> &str {
        self.sender.as_ref().map(|s| s.get(lang)).unwrap_or("?")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThreadBar {
    pub progress: u32,
    pub total: u32,
    pub due: L,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupMember {
    pub user_id: String,
    pub name: L,
    pub is_admin: bool,
    pub is_owner: bool,
    pub is_me: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub id: String,
    /// Topic identifier used by RestSend. Demo chats keep the local id.
    pub topic_id: String,
    pub name: L,
    pub kind: ChatKind,
    pub avatar: Avatar,
    pub presence: L,
    pub preview: L,
    pub time: L,
    pub unread: u32,
    pub mentions: u32,
    pub pinned: bool,
    pub muted: bool,
    pub remark: Option<L>,
    pub source: String,
    pub tag: Option<L>,
    pub thread: Option<ThreadBar>,
    pub messages: Vec<Message>,
    pub draft: String,
    pub reply_to: Option<String>,
    pub picker_for: Option<String>,
    pub members: u32,
}

/// Localized label for a contact/conversation source. Known integration
/// identifiers get friendly names; custom labels are shown verbatim.
pub fn source_display_label(source: &str, lang: Lang) -> String {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "email" | "e-mail" | "mail" => match lang {
            Lang::Zh => "邮箱".to_string(),
            Lang::En => "Email".to_string(),
        },
        "whatsapp" | "whats app" => "WhatsApp".to_string(),
        "wechat" | "weixin" | "微信" => match lang {
            Lang::Zh => "微信".to_string(),
            Lang::En => "WeChat".to_string(),
        },
        "openai" | "chatgpt" => "OpenAI".to_string(),
        "telegram" => "Telegram".to_string(),
        "slack" => "Slack".to_string(),
        "manual" => match lang {
            Lang::Zh => "手动".to_string(),
            Lang::En => "Manual".to_string(),
        },
        "import" => match lang {
            Lang::Zh => "导入".to_string(),
            Lang::En => "Import".to_string(),
        },
        "request" => match lang {
            Lang::Zh => "好友申请".to_string(),
            Lang::En => "Request".to_string(),
        },
        "api" | "openapi" => "API".to_string(),
        _ => {
            let mut label: String = trimmed.chars().take(24).collect();
            if trimmed.chars().count() > 24 {
                label.push('…');
            }
            label
        }
    }
}

impl Chat {
    /// Remark wins over the peer / group name in lists and headers.
    pub fn display_name(&self, lang: Lang) -> &str {
        self.remark
            .as_ref()
            .map(|r| r.get(lang))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.name.get(lang))
    }

    pub fn pending_count(&self) -> u32 {
        self.messages
            .iter()
            .filter(|m| {
                matches!(
                    m.kind,
                    MessageKind::Approval(ApprovalCard {
                        state: ApprovalState::Pending,
                        ..
                    })
                )
            })
            .count() as u32
    }

    pub fn message(&self, id: &str) -> Option<&Message> {
        self.messages.iter().find(|m| m.id == id)
    }

    pub fn message_mut(&mut self, id: &str) -> Option<&mut Message> {
        self.messages.iter_mut().find(|m| m.id == id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub user_id: String,
    pub name: String,
    pub avatar: String,
    pub remark: String,
    pub is_contact: bool,
    pub is_star: bool,
    pub is_blocked: bool,
    pub source: String,
    pub updated_at: String,
}

impl Contact {
    pub fn display_name(&self) -> &str {
        if !self.remark.trim().is_empty() {
            &self.remark
        } else if !self.name.trim().is_empty() {
            &self.name
        } else {
            &self.user_id
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactRequestView {
    pub id: String,
    pub from_user_id: String,
    pub to_user_id: String,
    pub from_name: String,
    pub from_avatar: String,
    pub to_name: String,
    pub to_avatar: String,
    pub reason: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

impl ContactRequestView {
    pub fn from_name(&self) -> &str {
        if self.from_name.trim().is_empty() {
            &self.from_user_id
        } else {
            &self.from_name
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactPrivacy {
    pub allow_add_contact: bool,
    pub require_contact_approval: bool,
}

impl Default for ContactPrivacy {
    fn default() -> Self {
        Self {
            allow_add_contact: true,
            require_contact_approval: true,
        }
    }
}

fn demo_contact(
    user_id: &str,
    name: &str,
    remark: &str,
    is_star: bool,
    source: &str,
    updated_at: &str,
) -> Contact {
    Contact {
        user_id: user_id.to_string(),
        name: name.to_string(),
        avatar: String::new(),
        remark: remark.to_string(),
        is_contact: true,
        is_star,
        is_blocked: false,
        source: source.to_string(),
        updated_at: updated_at.to_string(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RealAccount {
    pub endpoint: String,
    pub user_id: String,
    pub token: String,
}

impl RealAccount {
    /// Stable key for an account on an endpoint.
    pub fn session_key(&self) -> String {
        let endpoint = self.endpoint.trim_end_matches('/').to_lowercase();
        format!("{}|{}", endpoint, self.user_id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AccountStatus {
    Online,
    Connecting,
    Offline,
    NeedsReauth,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: L,
    pub kind: L,
    pub initials: L,
    pub hue: Hue,
    pub avatar_url: String,
    pub chats: Vec<Chat>,
    pub demo: bool,
    pub status: AccountStatus,
    pub real: Option<RealAccount>,
    /// Conversation last opened inside this account. Restored when switching back.
    pub active_chat: Option<String>,
    /// Locally known display names for real conversations.
    pub loaded_topics: Vec<String>,
    /// Bumped whenever conversations or their messages change so the UI can
    /// cache derived list/search views instead of rescanning every frame.
    pub view_revision: u64,
    /// Contacts for this account, ordered starred / updated first.
    pub contacts: Vec<Contact>,
    pub contacts_loaded: bool,
    pub contacts_total: u64,
    pub incoming_contact_requests: Vec<ContactRequestView>,
    pub outgoing_contact_requests: Vec<ContactRequestView>,
    pub contact_requests_loaded: bool,
    pub contact_privacy: ContactPrivacy,
    pub contact_privacy_loaded: bool,
}

impl Account {
    pub fn touch_view(&mut self) {
        self.view_revision = self.view_revision.wrapping_add(1);
    }

    pub fn sort_contacts(&mut self) {
        self.contacts.sort_by(|a, b| {
            b.is_star
                .cmp(&a.is_star)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.user_id.cmp(&b.user_id))
        });
    }

    pub fn contact(&self, user_id: &str) -> Option<&Contact> {
        self.contacts.iter().find(|contact| contact.user_id == user_id)
    }

    pub fn apply_contact(&mut self, contact: Contact) {        if contact.is_contact {
            if let Some(existing) = self
                .contacts
                .iter_mut()
                .find(|item| item.user_id == contact.user_id)
            {
                *existing = contact;
            } else {
                self.contacts.push(contact);
                self.contacts_total = self.contacts_total.saturating_add(1);
            }
        } else {
            let previous = self.contacts.len();
            self.contacts
                .retain(|item| item.user_id != contact.user_id);
            if self.contacts.len() < previous {
                self.contacts_total = self.contacts_total.saturating_sub(1);
            }
        }
        self.contacts_total = self.contacts_total.max(self.contacts.len() as u64);
        self.sort_contacts();
    }

    pub fn patch_contact(
        &mut self,
        user_id: &str,
        is_star: Option<bool>,
        is_blocked: Option<bool>,
        remark: Option<String>,
        source: Option<String>,
    ) -> bool {
        let Some(contact) = self
            .contacts
            .iter_mut()
            .find(|contact| contact.user_id == user_id)
        else {
            return false;
        };
        if let Some(value) = is_star {
            contact.is_star = value;
        }
        if let Some(value) = is_blocked {
            contact.is_blocked = value;
        }
        if let Some(value) = remark {
            contact.remark = value.trim().to_string();
        }
        if let Some(value) = source {
            contact.source = value.trim().to_string();
        }
        contact.updated_at = "9999-12-31T23:59:59Z".to_string();
        self.sort_contacts();
        true
    }

    pub fn replace_contacts(&mut self, contacts: Vec<Contact>, total: u64) {
        self.contacts = contacts;
        self.contacts_total = total.max(self.contacts.len() as u64);
        self.contacts_loaded = true;
        self.sort_contacts();
    }

    pub fn replace_contact_requests(
        &mut self,
        incoming: Vec<ContactRequestView>,
        outgoing: Vec<ContactRequestView>,
    ) {
        self.incoming_contact_requests = incoming;
        self.outgoing_contact_requests = outgoing;
        self.contact_requests_loaded = true;
    }

    pub fn add_contact_request(&mut self, request: ContactRequestView) {
        if let Some(existing) = self
            .outgoing_contact_requests
            .iter_mut()
            .find(|item| item.id == request.id || item.to_user_id == request.to_user_id)
        {
            *existing = request;
        } else {
            self.outgoing_contact_requests.push(request);
        }
    }

    pub fn remove_contact_request(&mut self, request_id: &str) {
        self.incoming_contact_requests
            .retain(|request| request.id != request_id);
        self.outgoing_contact_requests
            .retain(|request| request.id != request_id);
    }

    pub fn unread_total(&self) -> u32 {
        self.chats.iter().map(|c| c.unread).sum()
    }

    pub fn pending_total(&self) -> u32 {
        self.chats.iter().map(Chat::pending_count).sum()
    }

    pub fn chat(&self, id: &str) -> Option<&Chat> {
        self.chats.iter().find(|c| c.id == id)
    }

    pub fn chat_mut(&mut self, id: &str) -> Option<&mut Chat> {
        self.chats.iter_mut().find(|c| c.id == id)
    }
}

/// Result of queueing a text message locally.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentMessage {
    pub local_id: String,
    pub text: String,
    /// Chat id of the message being quoted, for the RestSend `reply_id` field.
    pub quote_chat_id: Option<String>,
    pub topic_id: String,
    pub chat_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppState {
    pub lang: Lang,
    pub theme: ThemeMode,
    pub accounts: Vec<Account>,
    pub active_account: usize,
    pub filter: Filter,
    pub kind_filter: Option<ChatKind>,
    pub tag_filter: Option<String>,
    pub search: String,
    pub panel_open: bool,
    pub panel_tab: PanelTab,
}

const WAVE: [f32; 30] = [
    0.26, 0.40, 0.60, 0.33, 0.80, 0.53, 0.93, 1.0, 0.47, 0.73, 0.33, 0.60, 0.87, 0.40, 0.67, 1.0,
    0.53, 0.26, 0.47, 0.80, 1.0, 0.60, 0.40, 0.73, 0.53, 0.87, 0.33, 0.67, 0.47, 0.26,
];

fn text_message(
    id: &str,
    from: Sender,
    sender: Option<L>,
    hue: Hue,
    time: &str,
    text: L,
    status: Option<MessageStatus>,
) -> Message {
    Message {
        id: id.to_string(),
        from,
        sender,
        hue,
        time: time.to_string(),
        kind: MessageKind::Text { text },
        reactions: Vec::new(),
        quote: None,
        status,
    }
}

fn reaction(kind: ReactionKind, count: u32, mine: bool) -> Reaction {
    Reaction { kind, count, mine }
}

fn run_message(
    id: &str,
    time: &str,
    title: L,
    summary: L,
    chips: Vec<L>,
    artifact: ArtifactCard,
    stat: L,
) -> Message {
    Message {
        id: id.to_string(),
        from: Sender::Agent,
        sender: Some(l("小岚", "Xiaolan")),
        hue: Hue::Plum,
        time: time.to_string(),
        kind: MessageKind::Run(RunCard {
            title,
            summary,
            chips,
            artifact: Some(artifact),
            stat,
        }),
        reactions: Vec::new(),
        quote: None,
        status: None,
    }
}

fn seed_work() -> Account {
    let xiaolan = l("小岚", "Xiaolan");
    let lin_xia = l("林夏", "Lin Xia");
    let su_he = l("苏禾", "Su He");
    let chen_mo = l("陈默", "Chen Mo");

    let mut m1 = text_message(
        "m1",
        Sender::Them,
        Some(lin_xia.clone()),
        Hue::Clay,
        "10:31",
        l(
            "定价页的对比表我补完了。小岚帮忙把竞品信息并进来吧，发布会前想给销售一版能直接用的。",
            "I finished the pricing comparison. Xiaolan, please fold in the competitor info — sales needs something they can use before launch.",
        ),
        None,
    );
    m1.reactions = vec![
        reaction(ReactionKind::Like, 2, false),
        reaction(ReactionKind::Star, 1, false),
    ];

    let mut m2 = text_message(
        "m2",
        Sender::Me,
        None,
        Hue::Forest,
        "10:33",
        l(
            "好，我让小岚一起整理。重点看专业版和团队版的差异，最好能直接给销售用。",
            "On it — I'll have Xiaolan pull it together. Focus on Pro vs. Team, and make it sales-ready.",
        ),
        Some(MessageStatus::Read),
    );
    m2.quote = Some(Quote {
        sender: lin_xia.clone(),
        text: l(
            "定价页的对比表我补完了，小岚帮忙把竞品信息并进来吧…",
            "I finished the pricing comparison. Xiaolan, please fold in…",
        ),
        reply_id: Some("m1".into()),
    });

    let mut m5 = Message {
        id: "m5".into(),
        from: Sender::Them,
        sender: Some(su_he.clone()),
        hue: Hue::Ocean,
        time: "10:40".into(),
        kind: MessageKind::Image(ImageCard {
            caption: l(
                "首页首屏按昨天说的收了一版，看看这个留白。",
                "Tightened the landing hero as discussed — how does the whitespace feel?",
            ),
            source: ImageSource::DemoLanding,
        }),
        reactions: vec![reaction(ReactionKind::Love, 2, true)],
        quote: None,
        status: None,
    };
    m5.quote = None;

    let recalled = Message {
        id: "m6".into(),
        from: Sender::Them,
        sender: Some(chen_mo.clone()),
        hue: Hue::Plum,
        time: "10:41".into(),
        kind: MessageKind::Recalled,
        reactions: Vec::new(),
        quote: None,
        status: None,
    };

    let voice = Message {
        id: "m7".into(),
        from: Sender::Them,
        sender: Some(chen_mo.clone()),
        hue: Hue::Plum,
        time: "10:41".into(),
        kind: MessageKind::Voice(VoiceCard {
            duration_secs: 24,
            waveform: WAVE.to_vec(),
            source: VoiceSource::Demo,
        }),
        reactions: Vec::new(),
        quote: None,
        status: None,
    };

    let launch = Chat {
        id: "launch".into(),
        topic_id: "demo-launch".into(),
        name: l("Q3 发布筹备", "Q3 Launch Prep"),
        kind: ChatKind::Group,
        avatar: Avatar::Group {
            members: vec![
                MemberAvatar { initials: l("林", "L"), hue: Hue::Clay },
                MemberAvatar { initials: l("苏", "S"), hue: Hue::Ocean },
                MemberAvatar { initials: l("陈", "C"), hue: Hue::Plum },
            ],
        },
        presence: l("6 位成员 · 1 位 Agent · 2 人在线", "6 members · 1 agent · 2 online"),
        preview: l("小岚：竞品定价已整理，等待你确认", "Xiaolan: pricing research is ready for your approval"),
        time: l("10:42", "10:42"),
        unread: 0,
        mentions: 0,
        muted: false,
        remark: Some(l("Q3 发布筹备 · 核心群", "Q3 Launch · Core team")),
        source: "email".into(),
        tag: Some(l("发布", "Launch")),
        pinned: true,
        thread: Some(ThreadBar { progress: 4, total: 7, due: l("7 月 18 日", "Jul 18") }),
        messages: vec![
            Message::divider("d-launch", l("今天 · 7 月 9 日 周四", "Today · Thu, Jul 9")),
            m1,
            m2,
            run_message(
                "m3",
                "10:36",
                l("竞品定价整理", "Competitor pricing research"),
                l(
                    "对比了 4 家同类产品的公开定价，整理出 3 条结论和一张可直接给销售用的对比表。",
                    "Compared public pricing for 4 similar products and produced 3 findings plus a sales-ready comparison sheet.",
                ),
                vec![l("4 家竞品", "4 competitors"), l("3 条结论", "3 findings")],
                ArtifactCard {
                    name: l("竞品定价对比表.xlsx", "pricing-comparison.xlsx"),
                    meta: l("24 KB · v2", "24 KB · v2"),
                    glyph: FileGlyph::Green,
                },
                l("用时 1 分 12 秒 · 4 个公开来源", "1m 12s · 4 public sources"),
            ),
            Message {
                id: "m4".into(),
                from: Sender::Agent,
                sender: Some(xiaolan.clone()),
                hue: Hue::Plum,
                time: "10:38".into(),
                kind: MessageKind::Approval(ApprovalCard {
                    action: l(
                        "将《竞品定价对比表》写入团队知识库",
                        "Save “pricing-comparison.xlsx” to the team knowledge base",
                    ),
                    scope: l(
                        "仅知远科技工作区 · 新增 1 个文件（24 KB）",
                        "Zhiyuan Tech workspace only · 1 new file (24 KB)",
                    ),
                    state: ApprovalState::Pending,
                }),
                reactions: Vec::new(),
                quote: None,
                status: None,
            },
            m5,
            recalled,
            voice,
            Message {
                id: "m8".into(),
                from: Sender::Them,
                sender: Some(l("Deploy Bot", "Deploy Bot")),
                hue: Hue::Ocean,
                time: "10:44".into(),
                kind: MessageKind::BotCard(BotCard {
                    title: l("发布 api v1.2.3", "Deploy api v1.2.3"),
                    subtitle: Some(l("production · deploy-bot", "production · deploy-bot")),
                    markdown: l(
                        "**变更内容**\n- 修复登录重试\n- 升级 SDK 到 0.4\n\n[查看流水线](https://example.com/pipeline)",
                        "**Changes**\n- fix login retry\n- bump SDK to 0.4\n\n[View pipeline](https://example.com/pipeline)",
                    ),
                    template: BotCardTemplate::Orange,
                    fields: vec![
                        BotCardField { label: l("服务", "Service"), value: l("api", "api") },
                        BotCardField { label: l("环境", "Environment"), value: l("生产环境", "production") },
                        BotCardField { label: l("提交", "Commit"), value: l("abc123f", "abc123f") },
                    ],
                    actions: vec![
                        BotCardAction {
                            id: "approve".into(),
                            label: l("批准", "Approve"),
                            style: "primary".into(),
                            action_type: "approval".into(),
                            url: None,
                            value: Some("approved".into()),
                            confirm: None,
                        },
                        BotCardAction {
                            id: "reject".into(),
                            label: l("拒绝", "Reject"),
                            style: "danger".into(),
                            action_type: "approval".into(),
                            url: None,
                            value: Some("rejected".into()),
                            confirm: None,
                        },
                        BotCardAction {
                            id: "logs".into(),
                            label: l("查看日志", "View logs"),
                            style: "default".into(),
                            action_type: "url".into(),
                            url: Some("https://example.com/logs/abc123f".into()),
                            value: None,
                            confirm: None,
                        },
                    ],
                    footer: Some(l("自动化 · deploy-bot", "Automation · deploy-bot")),
                    bot_id: Some("deploy".into()),
                    resolved: None,
                }),
                reactions: Vec::new(),
                quote: None,
                status: None,
            },
            Message {
                id: "m9".into(),
                from: Sender::Them,
                sender: Some(l("Deploy Bot", "Deploy Bot")),
                hue: Hue::Ocean,
                time: "10:45".into(),
                kind: MessageKind::Markdown {
                    text: l(
                        "### 发布检查\n**单元测试** 通过 · **集成测试** 进行中\n`npm run smoke` 将在部署后执行。",
                        "### Release checks\n**Unit tests** passed · **Integration** running\n`npm run smoke` runs after deploy.",
                    ),
                },
                reactions: Vec::new(),
                quote: None,
                status: None,
            },
        ],
        draft: String::new(),
        reply_to: None,
        picker_for: None,
        members: 6,
    };

    let agent_chat = Chat {
        id: "xiaolan".into(),
        topic_id: "demo-xiaolan".into(),
        name: l("小岚 · 研究助手", "Xiaolan · Research assistant"),
        kind: ChatKind::Agent,
        avatar: Avatar::Agent,
        presence: l("Agent · 在线 · 仅本账户可见", "Agent · online · visible only in this account"),
        preview: l(
            "已整理 3 篇竞品文章，需要我再做一页评审提纲吗？",
            "Summarised 3 competitor articles. Want a one-page review outline next?",
        ),
        time: l("10:18", "10:18"),
        unread: 2,
        mentions: 0,
        muted: false,
        remark: None,
        source: "openai".into(),
        tag: Some(l("AI 助手", "AI assistant")),
        pinned: false,
        thread: None,
        messages: vec![
            Message::divider("d-x", l("今天 · 7 月 9 日 周四", "Today · Thu, Jul 9")),
            text_message(
                "x1",
                Sender::Me,
                None,
                Hue::Forest,
                "10:05",
                l("帮我把这三篇竞品文章整理成要点，下午评审用。", "Pull the key points from these three competitor articles for this afternoon's review."),
                Some(MessageStatus::Read),
            ),
            run_message(
                "x2",
                "10:16",
                l("竞品文章要点整理", "Competitor article highlights"),
                l(
                    "按「定价、功能差异、目标客户」三类整理完毕，并标出了 3 处需要评审确认的差异。",
                    "Organised around pricing, feature gaps and target customers, with 3 differences flagged for review.",
                ),
                vec![l("3 篇文章", "3 articles"), l("3 类要点", "3 themes")],
                ArtifactCard {
                    name: l("竞品要点 · 评审版.md", "competitor-notes-review.md"),
                    meta: l("6 KB · v1", "6 KB · v1"),
                    glyph: FileGlyph::Violet,
                },
                l("用时 48 秒 · 3 个来源", "48s · 3 sources"),
            ),
            text_message(
                "x3",
                Sender::Agent,
                Some(xiaolan.clone()),
                Hue::Plum,
                "10:18",
                l("需要我再做一页 5 分钟的评审提纲吗？", "Should I turn this into a five-minute review outline?"),
                None,
            ),
        ],
        draft: String::new(),
        reply_to: None,
        picker_for: None,
        members: 2,
    };

    let linxia = Chat {
        id: "linxia".into(),
        topic_id: "demo-linxia".into(),
        name: lin_xia.clone(),
        kind: ChatKind::Direct,
        avatar: Avatar::Initials { initials: l("林", "L"), hue: Hue::Clay },
        presence: l("产品市场 · 在线", "Product marketing · online"),
        preview: l("发来一条语音 · 0:24", "Voice message · 0:24"),
        time: l("09:56", "09:56"),
        unread: 1,
        mentions: 0,
        muted: false,
        remark: Some(l("林夏（设计）", "Lin Xia (Design)")),
        source: "wechat".into(),
        tag: Some(l("客户", "Client")),
        pinned: false,
        thread: None,
        messages: vec![
            Message::divider("d-lx", l("今天 · 7 月 9 日 周四", "Today · Thu, Jul 9")),
            text_message(
                "lx1",
                Sender::Them,
                Some(lin_xia.clone()),
                Hue::Clay,
                "09:45",
                l("定价页的文案我顺了一版，你先看看方向对不对。", "I polished the pricing page copy. Does the direction feel right to you?"),
                None,
            ),
            text_message(
                "lx2",
                Sender::Me,
                None,
                Hue::Forest,
                "09:52",
                l("方向没问题。团队版那段可以再具体一点，直接说清楚适合几个人用。", "Direction works. Make the Team section more concrete — spell out the team size it fits."),
                Some(MessageStatus::Read),
            ),
            Message {
                id: "lx3".into(),
                from: Sender::Them,
                sender: Some(lin_xia.clone()),
                hue: Hue::Clay,
                time: "09:56".into(),
                kind: MessageKind::Voice(VoiceCard { duration_secs: 24, waveform: WAVE.to_vec(), source: VoiceSource::Demo }),
                reactions: Vec::new(),
                quote: None,
                status: None,
            },
        ],
        draft: String::new(),
        reply_to: None,
        picker_for: None,
        members: 2,
    };

    let design = Chat {
        id: "design".into(),
        topic_id: "demo-design".into(),
        name: l("设计评审", "Design review"),
        kind: ChatKind::Group,
        avatar: Avatar::Group {
            members: vec![
                MemberAvatar { initials: l("苏", "S"), hue: Hue::Ocean },
                MemberAvatar { initials: l("陈", "C"), hue: Hue::Plum },
                MemberAvatar { initials: l("林", "L"), hue: Hue::Clay },
            ],
        },
        presence: l("4 位成员 · 1 位 Agent", "4 members · 1 agent"),
        preview: l("苏禾：新版首页我把间距又收了一轮", "Su He: tightened the spacing on the new home page again"),
        time: l("昨天", "Yesterday"),
        unread: 0,
        mentions: 0,
        muted: false,
        remark: None,
        source: "email".into(),
        tag: Some(l("设计", "Design")),
        pinned: false,
        thread: None,
        messages: vec![
            Message::divider("d-design", l("昨天", "Yesterday")),
            text_message(
                "dg1",
                Sender::Them,
                Some(su_he.clone()),
                Hue::Ocean,
                "17:42",
                l("新版首页我把间距又收了一轮，明天上午发你们看。", "Tightened the spacing on the new home page again. I'll share it tomorrow morning."),
                None,
            ),
            text_message(
                "dg2",
                Sender::Me,
                None,
                Hue::Forest,
                "17:50",
                l("好，我明早第一件事看这个。", "Great — first thing I'll look at tomorrow."),
                Some(MessageStatus::Read),
            ),
        ],
        draft: String::new(),
        reply_to: None,
        picker_for: None,
        members: 4,
    };

    let chenmo = Chat {
        id: "chenmo".into(),
        topic_id: "demo-chenmo".into(),
        name: chen_mo.clone(),
        kind: ChatKind::Direct,
        avatar: Avatar::Initials {
            initials: l("陈", "C"),
            hue: Hue::Plum,
        },
        presence: l("解决方案 · 离线", "Solutions · offline"),
        preview: l(
            "周五客户演示的材料已更新",
            "Friday's customer demo deck is updated",
        ),
        time: l("昨天", "Yesterday"),
        unread: 0,
        mentions: 0,
        muted: false,
        remark: None,
        source: "whatsapp".into(),
        tag: None,
        pinned: false,
        thread: None,
        messages: vec![
            Message::divider("d-cm", l("昨天", "Yesterday")),
            text_message(
                "cm1",
                Sender::Them,
                Some(chen_mo.clone()),
                Hue::Plum,
                "16:10",
                l(
                    "周五客户演示的材料已经更新到共享目录了。",
                    "Friday's customer demo material is updated in the shared folder.",
                ),
                None,
            ),
            text_message(
                "cm2",
                Sender::Me,
                None,
                Hue::Forest,
                "16:22",
                l("收到，我今晚过一遍。", "Got it — I'll review it tonight."),
                Some(MessageStatus::Read),
            ),
        ],
        draft: String::new(),
        reply_to: None,
        picker_for: None,
        members: 2,
    };

    let finance = Chat {
        id: "finance".into(),
        topic_id: "demo-finance".into(),
        name: l("财务 · 报销", "Finance · Expenses"),
        kind: ChatKind::Group,
        avatar: Avatar::Group {
            members: vec![
                MemberAvatar {
                    initials: l("周", "Z"),
                    hue: Hue::Mint,
                },
                MemberAvatar {
                    initials: l("顾", "G"),
                    hue: Hue::Sand,
                },
                MemberAvatar {
                    initials: l("你", "Y"),
                    hue: Hue::Forest,
                },
            ],
        },
        presence: l("3 位成员", "3 members"),
        preview: l(
            "你：发票已经上传，麻烦帮忙看一下",
            "You: invoice uploaded — could you take a look?",
        ),
        time: l("周一", "Mon"),
        unread: 0,
        mentions: 0,
        muted: false,
        remark: None,
        source: "email".into(),
        tag: None,
        pinned: false,
        thread: None,
        messages: vec![
            Message::divider("d-fin", l("周一", "Monday")),
            text_message(
                "f1",
                Sender::Me,
                None,
                Hue::Forest,
                "11:20",
                l(
                    "发票已经上传，麻烦帮忙看一下。",
                    "Invoice uploaded — could you take a look?",
                ),
                Some(MessageStatus::Read),
            ),
            text_message(
                "f2",
                Sender::Them,
                Some(l("财务小周", "Zhou · Finance")),
                Hue::Mint,
                "11:26",
                l(
                    "收到，这周内走完流程。",
                    "Received — it will be processed this week.",
                ),
                None,
            ),
        ],
        draft: String::new(),
        reply_to: None,
        picker_for: None,
        members: 3,
    };

    Account {
        id: "demo-work".into(),
        name: l("知远科技", "Zhiyuan Tech"),
        kind: l("工作账户", "Work account"),
        initials: l("知", "Z"),
        hue: Hue::Forest,
        avatar_url: String::new(),
        chats: vec![launch, agent_chat, linxia, design, chenmo, finance],
        demo: true,
        status: AccountStatus::Online,
        real: None,
        active_chat: Some("launch".into()),
        loaded_topics: Vec::new(),
        view_revision: 0,
        contacts: vec![
            demo_contact(
                "linxia",
                "林夏",
                "林夏（设计）",
                true,
                "wechat",
                "2026-07-09T10:31:00+08:00",
            ),
            demo_contact(
                "chenmo",
                "陈默",
                "",
                false,
                "whatsapp",
                "2026-07-08T18:20:00+08:00",
            ),
        ],
        contacts_loaded: true,
        contacts_total: 2,
        incoming_contact_requests: vec![ContactRequestView {
            id: "demo-request-1".into(),
            from_user_id: "suhe".into(),
            to_user_id: "demo-work".into(),
            from_name: "苏禾".into(),
            from_avatar: String::new(),
            to_name: "知远科技".into(),
            to_avatar: String::new(),
            reason: "同一个设计评审项目，想加你为联系人同步进度。".into(),
            status: "pending".into(),
            created_at: "2026-07-09T10:20:00+08:00".into(),
            updated_at: "2026-07-09T10:20:00+08:00".into(),
        }],
        outgoing_contact_requests: Vec::new(),
        contact_requests_loaded: true,
        contact_privacy: ContactPrivacy::default(),
        contact_privacy_loaded: true,
    }
}

fn seed_personal() -> Account {
    let partner = Chat {
        id: "partner".into(),
        topic_id: "demo-partner".into(),
        name: l("设计合伙人", "Design partner"),
        kind: ChatKind::Direct,
        avatar: Avatar::Initials {
            initials: l("乔", "Q"),
            hue: Hue::Sand,
        },
        presence: l(
            "个人账户 · 仅本账户可见",
            "Personal account · visible only here",
        ),
        preview: l(
            "那版图标我更喜欢第二稿，晚点聊。",
            "I prefer the second icon draft — talk later.",
        ),
        time: l("10:12", "10:12"),
        unread: 1,
        mentions: 0,
        muted: false,
        remark: None,
        source: "wechat".into(),
        tag: None,
        pinned: false,
        thread: None,
        messages: vec![
            Message::divider("d-p", l("今天 · 7 月 9 日 周四", "Today · Thu, Jul 9")),
            text_message(
                "p1",
                Sender::Them,
                Some(l("乔", "Qiao")),
                Hue::Sand,
                "10:08",
                l(
                    "新一版的图标放上来了，小一点会不会更轻？",
                    "Posted the new icon set. Would a smaller size feel lighter?",
                ),
                None,
            ),
            text_message(
                "p2",
                Sender::Me,
                None,
                Hue::Forest,
                "10:10",
                l(
                    "是轻了，但 16px 下有点糊，我再收一下线条。",
                    "Lighter, yes, but a little muddy at 16px. I'll tidy the strokes.",
                ),
                Some(MessageStatus::Read),
            ),
            text_message(
                "p3",
                Sender::Them,
                Some(l("乔", "Qiao")),
                Hue::Sand,
                "10:12",
                l(
                    "那版图标我更喜欢第二稿，晚点聊。",
                    "I prefer the second icon draft — talk later.",
                ),
                None,
            ),
        ],
        draft: String::new(),
        reply_to: None,
        picker_for: None,
        members: 2,
    };

    let hike = Chat {
        id: "hike".into(),
        topic_id: "demo-hike".into(),
        name: l("周末徒步", "Weekend hike"),
        kind: ChatKind::Group,
        avatar: Avatar::Group {
            members: vec![
                MemberAvatar {
                    initials: l("哲", "Z"),
                    hue: Hue::Forest,
                },
                MemberAvatar {
                    initials: l("岚", "L"),
                    hue: Hue::Clay,
                },
                MemberAvatar {
                    initials: l("周", "W"),
                    hue: Hue::Ocean,
                },
            ],
        },
        presence: l("5 位成员", "5 members"),
        preview: l(
            "阿哲：路线我发群里了，周六 7 点集合。",
            "Zhe: posted the route — meet Saturday at 7.",
        ),
        time: l("昨天", "Yesterday"),
        unread: 0,
        mentions: 0,
        muted: false,
        remark: None,
        source: "whatsapp".into(),
        tag: None,
        pinned: false,
        thread: None,
        messages: vec![
            Message::divider("d-h", l("昨天", "Yesterday")),
            text_message(
                "h1",
                Sender::Them,
                Some(l("阿哲", "Zhe")),
                Hue::Forest,
                "20:15",
                l(
                    "路线我发群里了，周六 7 点集合。",
                    "Posted the route in the group — meet at 7 on Saturday.",
                ),
                None,
            ),
            text_message(
                "h2",
                Sender::Me,
                None,
                Hue::Forest,
                "20:20",
                l(
                    "收到，我带备用电池和急救包。",
                    "Got it — I'll bring spare batteries and a first-aid kit.",
                ),
                Some(MessageStatus::Read),
            ),
        ],
        draft: String::new(),
        reply_to: None,
        picker_for: None,
        members: 5,
    };

    let bills = Chat {
        id: "bills".into(),
        topic_id: "demo-bills".into(),
        name: l("账单与订阅", "Bills & subscriptions"),
        kind: ChatKind::Direct,
        avatar: Avatar::Initials {
            initials: l("账", "B"),
            hue: Hue::Mint,
        },
        presence: l("服务通知", "Service notifications"),
        preview: l(
            "本月订阅已扣款 ¥68.00",
            "This month's subscription was charged ¥68.00",
        ),
        time: l("周一", "Mon"),
        unread: 0,
        mentions: 0,
        muted: false,
        remark: None,
        source: "email".into(),
        tag: None,
        pinned: false,
        thread: None,
        messages: vec![
            Message::divider("d-b", l("周一", "Monday")),
            text_message(
                "b1",
                Sender::Them,
                Some(l("服务通知", "Service")),
                Hue::Mint,
                "08:00",
                l(
                    "本月订阅已扣款 ¥68.00。如需查看明细，请打开账单页面。",
                    "This month's subscription was charged ¥68.00. Open Billing for details.",
                ),
                None,
            ),
        ],
        draft: String::new(),
        reply_to: None,
        picker_for: None,
        members: 1,
    };

    Account {
        id: "demo-personal".into(),
        name: l("林默", "Lin Mo"),
        kind: l("个人账户", "Personal account"),
        initials: l("林", "L"),
        hue: Hue::Sand,
        avatar_url: String::new(),
        chats: vec![partner, hike, bills],
        demo: true,
        status: AccountStatus::Online,
        real: None,
        active_chat: Some("partner".into()),
        loaded_topics: Vec::new(),
        view_revision: 0,
        contacts: vec![demo_contact(
            "partner",
            "乔",
            "设计合伙人",
            true,
            "manual",
            "2026-07-09T10:12:00+08:00",
        )],
        contacts_loaded: true,
        contacts_total: 1,
        incoming_contact_requests: Vec::new(),
        outgoing_contact_requests: Vec::new(),
        contact_requests_loaded: true,
        contact_privacy: ContactPrivacy::default(),
        contact_privacy_loaded: true,
    }
}

impl AppState {
    /// Seeds the two onboarding demo accounts. Only used by tests and by the
    /// development preview (`RESTDESK_DEMO=1`).
    pub fn demo(lang: Lang, theme: ThemeMode) -> Self {
        Self {
            lang,
            theme,
            accounts: vec![seed_work(), seed_personal()],
            active_account: 0,
            filter: Filter::All,
            kind_filter: None,
            tag_filter: None,
            search: String::new(),
            panel_open: true,
            panel_tab: PanelTab::Context,
        }
    }

    /// Real product entry state: no fixture accounts unless demo mode is on.
    pub fn new(lang: Lang, theme: ThemeMode, include_demo: bool) -> Self {
        if include_demo {
            return Self::demo(lang, theme);
        }
        Self {
            lang,
            theme,
            accounts: Vec::new(),
            active_account: 0,
            filter: Filter::All,
            kind_filter: None,
            tag_filter: None,
            search: String::new(),
            panel_open: true,
            panel_tab: PanelTab::Context,
        }
    }

    pub fn active_account(&self) -> &Account {
        &self.accounts[self
            .active_account
            .min(self.accounts.len().saturating_sub(1))]
    }

    pub fn active_account_mut(&mut self) -> &mut Account {
        let index = self
            .active_account
            .min(self.accounts.len().saturating_sub(1));
        &mut self.accounts[index]
    }

    pub fn account_index(&self, id: &str) -> Option<usize> {
        self.accounts.iter().position(|a| a.id == id)
    }

    pub fn active_chat(&self) -> Option<&Chat> {
        let account = self.active_account();
        match &account.active_chat {
            Some(id) => account
                .chats
                .iter()
                .find(|c| &c.id == id)
                .or_else(|| account.chats.first()),
            None => account.chats.first(),
        }
    }

    pub fn active_chat_mut(&mut self) -> Option<&mut Chat> {
        let idx = self
            .active_account
            .min(self.accounts.len().saturating_sub(1));
        let account = self.accounts.get_mut(idx)?;
        let chat_id = account.active_chat.clone();
        let position = chat_id
            .and_then(|id| account.chats.iter().position(|c| c.id == id))
            .unwrap_or(0);
        account.chats.get_mut(position)
    }

    pub fn touch_active_chat_view(&mut self) {
        if self.accounts.is_empty() {
            return;
        }
        let index = self.active_account.min(self.accounts.len() - 1);
        self.accounts[index].touch_view();
    }

    pub fn touch_all_chat_views(&mut self) {
        for account in &mut self.accounts {
            account.touch_view();
        }
    }

    /// Switches account and restores that account's own view state.
    pub fn switch_account(&mut self, index: usize) -> bool {
        if index >= self.accounts.len() || index == self.active_account {
            return false;
        }
        self.active_account = index;
        self.filter = Filter::All;
        self.kind_filter = None;
        self.tag_filter = None;
        self.search.clear();
        self.panel_tab = PanelTab::Context;
        true
    }

    /// Marks a conversation as read and makes it active inside the account.
    pub fn select_chat(&mut self, chat_id: &str) -> bool {
        let account = self.active_account_mut();
        let Some(chat) = account.chats.iter_mut().find(|c| c.id == chat_id) else {
            return false;
        };
        chat.unread = 0;
        chat.mentions = 0;
        chat.picker_for = None;
        account.active_chat = Some(chat_id.to_string());
        account.touch_view();
        self.panel_tab = PanelTab::Context;
        true
    }

    /// Toggles pin/sticky, returns the new value.
    pub fn toggle_chat_pin(&mut self, chat_id: &str) -> Option<bool> {
        let pinned = {
            let chat = self.active_account_mut().chat_mut(chat_id)?;
            chat.pinned = !chat.pinned;
            chat.pinned
        };
        self.touch_active_chat_view();
        Some(pinned)
    }

    /// Toggles mute, returns the new value.
    pub fn toggle_chat_mute(&mut self, chat_id: &str) -> Option<bool> {
        let muted = {
            let chat = self.active_account_mut().chat_mut(chat_id)?;
            chat.muted = !chat.muted;
            chat.muted
        };
        self.touch_active_chat_view();
        Some(muted)
    }

    pub fn set_chat_remark(&mut self, chat_id: &str, remark: Option<String>) -> bool {
        {
            let Some(chat) = self.active_account_mut().chat_mut(chat_id) else {
                return false;
            };
            chat.remark = remark
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
                .map(L::same);
        }
        self.touch_active_chat_view();
        true
    }

    /// Sets or clears the origin/integration source on a conversation.
    pub fn set_chat_source(&mut self, chat_id: &str, source: Option<String>) -> bool {
        {
            let Some(chat) = self.active_account_mut().chat_mut(chat_id) else {
                return false;
            };
            chat.source = source
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
                .unwrap_or_default();
        }
        self.touch_active_chat_view();
        true
    }

    /// Sets or clears a custom grouping tag on a conversation.
    pub fn set_chat_tag(&mut self, chat_id: &str, tag: Option<String>) -> bool {
        {
            let Some(chat) = self.active_account_mut().chat_mut(chat_id) else {
                return false;
            };
            chat.tag = tag
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
                .map(L::same);
        }
        self.touch_active_chat_view();
        true
    }

    pub fn set_filter(&mut self, filter: Filter) {
        self.filter = filter;
    }

    pub fn set_kind_filter(&mut self, kind: Option<ChatKind>) {
        self.kind_filter = kind;
    }

    pub fn set_tag_filter(&mut self, tag: Option<String>) {
        self.tag_filter = tag
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty());
    }

    /// Distinct custom tags on this account with their total unread count.
    #[allow(dead_code)]
    pub fn tag_summaries(&self) -> Vec<(L, u32)> {
        let mut map: std::collections::BTreeMap<String, (L, u32)> =
            std::collections::BTreeMap::new();
        for chat in &self.active_account().chats {
            if let Some(tag) = &chat.tag {
                let entry = map
                    .entry(tag.zh.clone())
                    .or_insert_with(|| (tag.clone(), 0));
                entry.1 = entry.1.saturating_add(chat.unread);
            }
        }
        map.into_values().collect()
    }

    #[cfg(test)]
    pub fn toggle_panel(&mut self) {
        self.panel_open = !self.panel_open;
    }

    pub fn toggle_theme(&mut self) {
        self.theme = self.theme.toggled();
    }

    #[cfg(test)]
    pub fn toggle_language(&mut self) {
        self.lang = self.lang.toggle();
    }

    /// Indices into the active account's chats after applying filter and search.
    #[allow(dead_code)]
    pub fn visible_chat_indices(&self) -> Vec<usize> {
        let query = self.search.trim().to_lowercase();
        let mut indices: Vec<usize> = self
            .active_account()
            .chats
            .iter()
            .enumerate()
            .filter(|(_, chat)| match self.filter {
                Filter::All => true,
                Filter::Unread => chat.unread > 0,
                Filter::Needs => chat.pending_count() > 0,
            })
            .filter(|(_, chat)| match self.kind_filter {
                Some(kind) => chat.kind == kind,
                None => true,
            })
            .filter(|(_, chat)| match &self.tag_filter {
                Some(tag) => chat
                    .tag
                    .as_ref()
                    .is_some_and(|chat_tag| chat_tag.zh == *tag),
                None => true,
            })
            .filter(|(_, chat)| {
                if query.is_empty() {
                    return true;
                }
                let tag_zh = chat.tag.as_ref().map(|t| t.zh.as_str()).unwrap_or("");
                let tag_en = chat.tag.as_ref().map(|t| t.en.as_str()).unwrap_or("");
                let source_zh = source_display_label(&chat.source, Lang::Zh);
                let source_en = source_display_label(&chat.source, Lang::En);
                let haystack = format!(
                    "{} {} {} {} {} {} {} {} {}",
                    chat.display_name(Lang::Zh),
                    chat.display_name(Lang::En),
                    chat.preview.zh,
                    chat.preview.en,
                    tag_zh,
                    tag_en,
                    chat.source,
                    source_zh,
                    source_en
                )
                .to_lowercase();
                if haystack.contains(&query) {
                    return true;
                }
                // Also search locally cached messages in every conversation.
                chat.messages.iter().any(|message| {
                    [Lang::Zh, Lang::En].iter().any(|lang| {
                        message
                            .plain_text(*lang)
                            .is_some_and(|text| text.to_lowercase().contains(&query))
                    })
                })
            })
            .map(|(index, _)| index)
            .collect();
        // Pinned conversations float to the top, keeping the server order inside groups.
        let chats = &self.active_account().chats;
        indices.sort_by_key(|&index| !chats[index].pinned);
        indices
    }

    pub fn accounts_unread_total(&self) -> u32 {
        self.accounts.iter().map(Account::unread_total).sum()
    }

    pub fn add_real_account(
        &mut self,
        real: RealAccount,
        display_name: &str,
        avatar: &str,
    ) -> usize {
        let key = real.session_key();
        if let Some(index) = self.accounts.iter().position(|a| a.id == key) {
            self.active_account = index;
            return index;
        }
        let hue = Hue::from_seed(&key);
        let initial = display_name.chars().next().unwrap_or('?').to_string();
        self.accounts.push(Account {
            id: key.clone(),
            name: L::same(display_name.to_string()),
            kind: l("RestSend 账户", "RestSend account"),
            initials: L::same(initial),
            hue,
            avatar_url: avatar.to_string(),
            chats: Vec::new(),
            demo: false,
            status: AccountStatus::Connecting,
            real: Some(real),
            active_chat: None,
            loaded_topics: Vec::new(),
            view_revision: 0,
            contacts: Vec::new(),
            contacts_loaded: false,
            contacts_total: 0,
            incoming_contact_requests: Vec::new(),
            outgoing_contact_requests: Vec::new(),
            contact_requests_loaded: false,
            contact_privacy: ContactPrivacy::default(),
            contact_privacy_loaded: false,
        });
        let index = self.accounts.len() - 1;
        self.active_account = index;
        self.filter = Filter::All;
        self.kind_filter = None;
        self.tag_filter = None;
        self.search.clear();
        self.panel_tab = PanelTab::Context;
        index
    }

    pub fn remove_account(&mut self, index: usize) -> bool {
        let Some(account) = self.accounts.get(index) else {
            return false;
        };
        if account.demo {
            return false;
        }
        self.accounts.remove(index);
        if self.accounts.is_empty() {
            self.active_account = 0;
        } else if self.active_account >= self.accounts.len() {
            self.active_account = self.accounts.len() - 1;
        } else if index < self.active_account {
            self.active_account -= 1;
        }
        true
    }

    /// Replaces real-account chats from the latest conversation snapshots, preserving
    /// the active chat and any locally queued messages whose ids still exist.
    #[cfg(test)]
    pub fn replace_chats(&mut self, account_id: &str, mut chats: Vec<Chat>) {
        let Some(account) = self.accounts.iter_mut().find(|a| a.id == account_id) else {
            return;
        };
        let active = account.active_chat.clone();
        for chat in &mut chats {
            if let Some(old) = account.chats.iter().find(|c| c.id == chat.id) {
                // Keep local-only state across sync snapshots. A conversation summary
                // must not replace the fresher preview of a timeline already loaded.
                chat.unread = old.unread.max(chat.unread);
                chat.draft = old.draft.clone();
                chat.reply_to = old.reply_to.clone();
                chat.picker_for = None;
                if !old.messages.is_empty() {
                    chat.preview = old.preview.clone();
                    chat.time = old.time.clone();
                }
                // A topic-info lookup may already have resolved the real group name and
                // member count. Do not let a later, unnamed conversation snapshot erase it.
                let old_has_name = !old.name.zh.starts_with("Group · ")
                    && old.name.zh != old.topic_id
                    && !old.name.zh.trim().is_empty();
                let new_is_fallback =
                    chat.name.zh.starts_with("Group · ") || chat.name.zh.trim().is_empty();
                if old_has_name && new_is_fallback {
                    chat.name = old.name.clone();
                    chat.avatar = old.avatar.clone();
                    chat.presence = old.presence.clone();
                    chat.members = old.members;
                }
                if chat.messages.is_empty() {
                    chat.messages = old.messages.clone();
                }
            }
        }
        account.chats = chats;
        if let Some(active) = active {
            if account.chats.iter().any(|c| c.id == active) {
                account.active_chat = Some(active);
            } else {
                account.active_chat = account.chats.first().map(|c| c.id.clone());
            }
        } else {
            account.active_chat = account.chats.first().map(|c| c.id.clone());
        }
    }

    /// Adds or updates a conversation in a real account.
    pub fn upsert_chat(&mut self, account_id: &str, chat: Chat) {
        let Some(account) = self.accounts.iter_mut().find(|a| a.id == account_id) else {
            return;
        };
        if let Some(existing) = account.chats.iter_mut().find(|c| c.id == chat.id) {
            let old_unread = existing.unread;
            let is_active = account.active_chat.as_deref() == Some(chat.id.as_str());
            let draft = std::mem::take(&mut existing.draft);
            let reply = existing.reply_to.take();
            let messages = std::mem::take(&mut existing.messages);
            let had_timeline = !messages.is_empty();
            let old_preview = existing.preview.clone();
            let old_time = existing.time.clone();
            let old_has_name = !existing.name.zh.starts_with("Group · ")
                && existing.name.zh != existing.topic_id
                && !existing.name.zh.trim().is_empty();
            let new_is_fallback =
                chat.name.zh.starts_with("Group · ") || chat.name.zh.trim().is_empty();
            let keep_meta = if old_has_name && new_is_fallback {
                Some((
                    existing.name.clone(),
                    existing.avatar.clone(),
                    existing.presence.clone(),
                    existing.members,
                ))
            } else {
                None
            };
            *existing = chat;
            if let Some((name, avatar, presence, members)) = keep_meta {
                existing.name = name;
                existing.avatar = avatar;
                existing.presence = presence;
                existing.members = members;
            }
            existing.unread = if is_active {
                0
            } else {
                existing.unread.max(old_unread)
            };
            existing.draft = draft;
            existing.reply_to = reply;
            if had_timeline {
                // The loaded timeline is fresher than a conversation summary.
                existing.preview = old_preview;
                existing.time = old_time;
            }
            if existing.messages.is_empty() {
                existing.messages = messages;
            }
        } else {
            let is_first = account.chats.is_empty();
            let id = chat.id.clone();
            account.chats.insert(0, chat);
            if is_first || account.active_chat.is_none() {
                account.active_chat = Some(id);
            }
        }
        account.touch_view();
    }

    #[cfg(test)]
    pub fn set_active_chat_by_id(&mut self, account_id: &str, chat_id: &str) {
        if let Some(account) = self.accounts.iter_mut().find(|a| a.id == account_id) {
            if account.chats.iter().any(|c| c.id == chat_id) {
                account.active_chat = Some(chat_id.to_string());
                account.touch_view();
            }
        }
    }

    /// Queues a text message locally. Returns the data the service layer needs
    /// to publish it through RestSend; demo accounts stop at the local step.
    pub fn send_text(&mut self, text: &str) -> Option<SentMessage> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let lang = self.lang;
        let is_demo = self.active_account().demo;
        let chat = self.active_chat_mut()?;
        let counter = chat.messages.len() + 1;
        let id = format!("local-{}-{}-{}", chat.id, counter, now_millis());
        let quote_id = chat.reply_to.clone();
        let quote = quote_id
            .as_deref()
            .and_then(|target| chat.message(target))
            .map(|target| {
                let snippet = target
                    .plain_text(lang)
                    .unwrap_or_else(|| match target.kind {
                        MessageKind::Run(_) => l("Agent 运行结果", "Agent run result")
                            .get(lang)
                            .to_string(),
                        MessageKind::Approval(_) => {
                            l("审批请求", "Approval request").get(lang).to_string()
                        }
                        _ => String::new(),
                    });
                let short: String = snippet.chars().take(48).collect();
                Quote {
                    sender: target.sender.clone().unwrap_or_else(|| l("我", "Me")),
                    text: L::same(short),
                    reply_id: Some(target.id.clone()),
                }
            });
        let status = if is_demo {
            MessageStatus::Sent
        } else {
            MessageStatus::Sending
        };
        let message = Message {
            id: id.clone(),
            from: Sender::Me,
            sender: None,
            hue: Hue::Forest,
            time: now_hhmm(),
            kind: MessageKind::Text {
                text: L::same(text),
            },
            reactions: Vec::new(),
            quote,
            status: Some(status),
        };
        let preview = L::same(text);
        chat.messages.push(message);
        chat.preview = preview;
        chat.time = l("刚刚", "now");
        chat.draft.clear();
        chat.reply_to = None;
        chat.unread = 0;
        let sent = SentMessage {
            local_id: id,
            text: text.to_string(),
            quote_chat_id: quote_id,
            topic_id: chat.topic_id.clone(),
            chat_id: chat.id.clone(),
        };
        self.touch_active_chat_view();
        Some(sent)
    }

    pub fn set_draft(&mut self, draft: String) {
        if let Some(chat) = self.active_chat_mut() {
            chat.draft = draft;
        }
    }

    fn next_local_id(chat: &Chat, prefix: &str) -> String {
        format!(
            "local-{}-{}-{}-{}",
            prefix,
            chat.id,
            chat.messages.len() + 1,
            now_millis()
        )
    }

    /// Queues an image from a local file. The UI loads and paints the bitmap; the
    /// service layer uploads the same file for real accounts.
    pub fn send_image(&mut self, path: PathBuf) -> Option<SentMessage> {
        let is_demo = self.active_account().demo;
        let chat = self.active_chat_mut()?;
        let id = Self::next_local_id(chat, "img");
        let quote_id = chat.reply_to.take();
        let status = if is_demo {
            MessageStatus::Sent
        } else {
            MessageStatus::Sending
        };
        chat.messages.push(Message {
            id: id.clone(),
            from: Sender::Me,
            sender: None,
            hue: Hue::Forest,
            time: now_hhmm(),
            kind: MessageKind::Image(ImageCard {
                caption: l("图片", "Image"),
                source: ImageSource::File(path),
            }),
            reactions: Vec::new(),
            quote: None,
            status: Some(status),
        });
        chat.preview = l("[图片]", "[Image]");
        chat.time = l("刚刚", "now");
        chat.unread = 0;
        chat.picker_for = None;
        let sent = SentMessage {
            local_id: id,
            text: String::new(),
            quote_chat_id: quote_id,
            topic_id: chat.topic_id.clone(),
            chat_id: chat.id.clone(),
        };
        self.touch_active_chat_view();
        Some(sent)
    }

    /// Queues a file attachment from a local path.
    pub fn send_file(&mut self, path: PathBuf) -> Option<SentMessage> {
        let is_demo = self.active_account().demo;
        let chat = self.active_chat_mut()?;
        let id = Self::next_local_id(chat, "file");
        let quote_id = chat.reply_to.take();
        let status = if is_demo {
            MessageStatus::Sent
        } else {
            MessageStatus::Sending
        };
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".into());
        let size = std::fs::metadata(&path)
            .map(|m| {
                let bytes = m.len();
                if bytes >= 1024 * 1024 {
                    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
                } else {
                    format!("{} KB", (bytes / 1024).max(1))
                }
            })
            .unwrap_or_else(|_| "—".into());
        chat.messages.push(Message {
            id: id.clone(),
            from: Sender::Me,
            sender: None,
            hue: Hue::Forest,
            time: now_hhmm(),
            kind: MessageKind::File(FileCard {
                name: L::same(file_name.clone()),
                size: L::same(size),
                source: FileSource::Local(path),
            }),
            reactions: Vec::new(),
            quote: None,
            status: Some(status),
        });
        chat.preview = L::new(format!("[文件] {file_name}"), format!("[File] {file_name}"));
        chat.time = l("刚刚", "now");
        chat.unread = 0;
        chat.picker_for = None;
        let sent = SentMessage {
            local_id: id,
            text: String::new(),
            quote_chat_id: quote_id,
            topic_id: chat.topic_id.clone(),
            chat_id: chat.id.clone(),
        };
        self.touch_active_chat_view();
        Some(sent)
    }

    /// Queues a recorded voice note backed by a local WAV file.
    pub fn send_voice(
        &mut self,
        path: PathBuf,
        duration_secs: u32,
        waveform: Vec<f32>,
    ) -> Option<SentMessage> {
        let is_demo = self.active_account().demo;
        let chat = self.active_chat_mut()?;
        let id = Self::next_local_id(chat, "voice");
        let status = if is_demo {
            MessageStatus::Sent
        } else {
            MessageStatus::Sending
        };
        chat.messages.push(Message {
            id: id.clone(),
            from: Sender::Me,
            sender: None,
            hue: Hue::Forest,
            time: now_hhmm(),
            kind: MessageKind::Voice(VoiceCard {
                duration_secs: duration_secs.max(1),
                waveform,
                source: VoiceSource::File(path),
            }),
            reactions: Vec::new(),
            quote: None,
            status: Some(status),
        });
        chat.preview = l("[语音]", "[Voice]");
        chat.time = l("刚刚", "now");
        chat.unread = 0;
        chat.picker_for = None;
        let sent = SentMessage {
            local_id: id,
            text: String::new(),
            quote_chat_id: None,
            topic_id: chat.topic_id.clone(),
            chat_id: chat.id.clone(),
        };
        self.touch_active_chat_view();
        Some(sent)
    }

    pub fn set_reply_target(&mut self, message_id: &str) -> bool {
        let Some(chat) = self.active_chat_mut() else {
            return false;
        };
        if !chat.messages.iter().any(|m| m.id == message_id)
            || chat.message(message_id).is_some_and(Message::is_recalled)
        {
            return false;
        }
        chat.reply_to = Some(message_id.to_string());
        true
    }

    pub fn clear_reply(&mut self) {
        if let Some(chat) = self.active_chat_mut() {
            chat.reply_to = None;
        }
    }

    pub fn toggle_picker(&mut self, message_id: &str) {
        if let Some(chat) = self.active_chat_mut() {
            chat.picker_for = if chat.picker_for.as_deref() == Some(message_id) {
                None
            } else {
                Some(message_id.to_string())
            };
        }
    }

    pub fn close_picker(&mut self) {
        if let Some(chat) = self.active_chat_mut() {
            chat.picker_for = None;
        }
    }

    /// Adds or removes the current user's reaction. Returns false if the message
    /// cannot be reacted to.
    pub fn toggle_reaction(&mut self, message_id: &str, kind: ReactionKind) -> bool {
        let Some(chat) = self.active_chat_mut() else {
            return false;
        };
        let Some(message) = chat.message_mut(message_id) else {
            return false;
        };
        if message.is_recalled() || message.is_divider() {
            return false;
        }
        if let Some(existing) = message.reactions.iter_mut().find(|r| r.kind == kind) {
            if existing.mine {
                existing.mine = false;
                existing.count = existing.count.saturating_sub(1);
                if existing.count == 0 {
                    message
                        .reactions
                        .retain(|r| !(r.kind == kind && r.count == 0 && !r.mine));
                }
            } else {
                existing.mine = true;
                existing.count += 1;
            }
        } else {
            message.reactions.push(Reaction {
                kind,
                count: 1,
                mine: true,
            });
        }
        chat.picker_for = None;
        true
    }

    pub fn resolve_approval(&mut self, message_id: &str, approve: bool) -> bool {
        let Some(chat) = self.active_chat_mut() else {
            return false;
        };
        let Some(message) = chat.message_mut(message_id) else {
            return false;
        };
        let MessageKind::Approval(card) = &mut message.kind else {
            return false;
        };
        if card.state != ApprovalState::Pending {
            return false;
        }
        card.state = if approve {
            ApprovalState::Approved
        } else {
            ApprovalState::Denied
        };
        self.touch_active_chat_view();
        true
    }

    /// Marks one of the user's own messages as recalled. Demo runs locally;
    /// real accounts additionally call the core `do_recall`.
    pub fn recall_message(&mut self, message_id: &str) -> bool {
        let Some(chat) = self.active_chat_mut() else {
            return false;
        };
        let Some(message) = chat.message_mut(message_id) else {
            return false;
        };
        if message.from != Sender::Me || message.is_recalled() || message.is_divider() {
            return false;
        }
        message.kind = MessageKind::Recalled;
        message.reactions.clear();
        message.quote = None;
        message.status = None;
        chat.reply_to = None;
        chat.picker_for = None;
        self.touch_active_chat_view();
        true
    }

    /// Appends an incoming text message to an existing chat, creating the chat if
    /// necessary. Used by the RestSend service bridge.
    #[cfg(test)]
    pub fn push_incoming_text(
        &mut self,
        account_id: &str,
        chat_id: &str,
        sender: &str,
        text: &str,
        time: &str,
        hue: Hue,
        mark_unread: bool,
    ) {
        let Some(account) = self.accounts.iter_mut().find(|a| a.id == account_id) else {
            return;
        };
        if !account.chats.iter().any(|c| c.id == chat_id) {
            account.chats.insert(
                0,
                Chat {
                    id: chat_id.to_string(),
                    topic_id: chat_id.to_string(),
                    name: L::same(sender),
                    kind: if chat_id.contains("topic_") || chat_id.contains("group") {
                        ChatKind::Group
                    } else {
                        ChatKind::Direct
                    },
                    avatar: Avatar::Initials {
                        initials: L::same(sender.chars().next().unwrap_or('?').to_string()),
                        hue,
                    },
                    presence: L::same(""),
                    preview: L::same(text),
                    time: L::same(time),
                    unread: 0,
                    mentions: 0,
                    muted: false,
                    remark: None,
                    source: String::new(),
                    tag: None,
                    pinned: false,
                    thread: None,
                    messages: Vec::new(),
                    draft: String::new(),
                    reply_to: None,
                    picker_for: None,
                    members: 2,
                },
            );
        }
        let active = account.active_chat.as_deref() == Some(chat_id);
        let is_first = account.active_chat.is_none();
        let chat = account
            .chats
            .iter_mut()
            .find(|c| c.id == chat_id)
            .expect("chat inserted above");
        let msg_id = format!("in-{}-{}", chat_id, chat.messages.len() + 1);
        chat.messages.push(Message {
            id: msg_id,
            from: Sender::Them,
            sender: Some(L::same(sender)),
            hue,
            time: time.to_string(),
            kind: MessageKind::Text {
                text: L::same(text),
            },
            reactions: Vec::new(),
            quote: None,
            status: None,
        });
        chat.preview = L::same(text);
        chat.time = L::same(time);
        if mark_unread && !active {
            chat.unread = chat.unread.saturating_add(1);
        }
        if is_first {
            account.active_chat = Some(chat_id.to_string());
        }
    }
}

pub fn now_millis() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub fn now_hhmm() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let minutes = (secs / 60) % (24 * 60);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        AppState::demo(Lang::Zh, ThemeMode::Light)
    }

    #[test]
    fn real_only_state_is_empty_until_login_and_after_last_removal() {
        let mut s = AppState::new(Lang::Zh, ThemeMode::Light, false);
        assert!(s.accounts.is_empty());
        assert_eq!(s.accounts_unread_total(), 0);
        let idx = s.add_real_account(
            RealAccount {
                endpoint: "https://chat.ruzhila.cn".into(),
                user_id: "bob".into(),
                token: "t".into(),
            },
            "bob",
            "",
        );
        assert_eq!(idx, 0);
        assert_eq!(s.active_account().name.zh, "bob");
        assert!(s.remove_account(0));
        assert!(s.accounts.is_empty());
        assert_eq!(s.active_account, 0);
        assert!(!s.remove_account(0));
    }

    #[test]
    fn demo_seed_matches_the_concept() {
        let s = state();
        assert_eq!(s.accounts.len(), 2);
        assert_eq!(s.accounts[0].unread_total(), 3);
        assert_eq!(s.accounts[0].pending_total(), 1);
        assert_eq!(s.accounts[1].unread_total(), 1);
        assert_eq!(s.accounts_unread_total(), 4);
        let launch = s.accounts[0].chat("launch").unwrap();
        assert_eq!(launch.kind, ChatKind::Group);
        assert_eq!(launch.pending_count(), 1);
        assert!(matches!(
            launch.message("m3").unwrap().kind,
            MessageKind::Run(_)
        ));
        assert!(matches!(
            launch.message("m4").unwrap().kind,
            MessageKind::Approval(_)
        ));
        assert!(matches!(
            launch.message("m5").unwrap().kind,
            MessageKind::Image(_)
        ));
        assert!(matches!(
            launch.message("m7").unwrap().kind,
            MessageKind::Voice(_)
        ));
        assert!(launch.message("m6").unwrap().is_recalled());
        assert!(s.accounts[0].chat("xiaolan").unwrap().unread == 2);
    }

    #[test]
    fn contacts_sort_patch_and_remove() {
        let mut s = state();
        let account = &mut s.accounts[0];
        assert_eq!(account.contacts.len(), 2);
        assert_eq!(account.contacts[0].user_id, "linxia");
        assert!(account.patch_contact(
            "chenmo",
            Some(true),
            Some(true),
            Some("同事".into()),
            Some("import".into()),
        ));
        assert_eq!(account.contacts[0].user_id, "chenmo");
        assert_eq!(account.contacts[0].remark, "同事");
        assert!(account.contacts[0].is_blocked);
        account.apply_contact(Contact {
            user_id: "new-user".into(),
            name: "New User".into(),
            avatar: String::new(),
            remark: String::new(),
            is_contact: true,
            is_star: false,
            is_blocked: false,
            source: "manual".into(),
            updated_at: "2026-07-10T09:00:00+08:00".into(),
        });
        assert_eq!(account.contacts.len(), 3);
        assert_eq!(account.contacts_total, 3);
        account.apply_contact(Contact {
            user_id: "new-user".into(),
            is_contact: false,
            ..Contact {
                user_id: String::new(),
                name: String::new(),
                avatar: String::new(),
                remark: String::new(),
                is_contact: false,
                is_star: false,
                is_blocked: false,
                source: String::new(),
                updated_at: String::new(),
            }
        });
        assert_eq!(account.contacts.len(), 2);
        assert_eq!(account.contacts_total, 2);
    }

    #[test]
    fn localised_demo_content_switches_language() {
        let s = state();
        let chat = s.active_chat().unwrap();
        assert_eq!(chat.name.get(Lang::Zh), "Q3 发布筹备");
        assert_eq!(chat.name.get(Lang::En), "Q3 Launch Prep");
        assert_eq!(L::same("hello").get(Lang::Zh), "hello");
    }

    #[test]
    fn switching_accounts_restores_their_own_active_chat() {
        let mut s = state();
        assert_eq!(s.active_account().id, "demo-work");
        assert!(s.select_chat("xiaolan"));
        assert_eq!(s.active_chat().unwrap().id, "xiaolan");
        assert_eq!(s.active_account().chat("xiaolan").unwrap().unread, 0);
        assert!(s.switch_account(1));
        assert_eq!(s.active_account().id, "demo-personal");
        assert_eq!(s.active_chat().unwrap().id, "partner");
        assert!(!s.switch_account(1));
        assert!(!s.switch_account(9));
        assert!(s.switch_account(0));
        assert_eq!(s.active_chat().unwrap().id, "xiaolan");
        assert_eq!(s.accounts[0].unread_total(), 1); // Lin Xia's thread is still unread
        assert_eq!(s.accounts[0].chat("xiaolan").unwrap().unread, 0);
    }

    #[test]
    fn selecting_a_chat_clears_only_that_unread_count() {
        let mut s = state();
        assert!(s.select_chat("linxia"));
        assert_eq!(s.active_account().chat("linxia").unwrap().unread, 0);
        assert_eq!(s.active_account().chat("xiaolan").unwrap().unread, 2);
        assert_eq!(s.active_account().unread_total(), 2);
        assert!(!s.select_chat("missing"));
    }

    #[test]
    fn files_preferences_and_mention_clearing_work() {
        let mut s = state();
        let path = std::env::temp_dir().join("restsend-desktop-file-test.txt");
        std::fs::write(&path, b"hello file").unwrap();
        let sent = s.send_file(path.clone()).expect("file queued");
        assert!(sent.local_id.starts_with("local-file-launch-"));
        let last = s.active_chat().unwrap().messages.last().unwrap();
        match &last.kind {
            MessageKind::File(card) => {
                assert_eq!(card.name.zh, "restsend-desktop-file-test.txt");
                assert_eq!(card.source, FileSource::Local(path.clone()));
            }
            _ => panic!("expected file"),
        }
        assert!(s.active_chat().unwrap().preview.zh.starts_with("[文件]"));
        let id = s.active_chat().unwrap().id.clone();
        assert_eq!(s.toggle_chat_pin(&id), Some(false)); // demo launch starts pinned
        assert_eq!(s.toggle_chat_pin(&id), Some(true));
        assert_eq!(s.toggle_chat_mute(&id), Some(true));
        assert!(s.set_chat_remark(&id, Some("  Launch room  ".into())));
        assert_eq!(
            s.active_chat().unwrap().display_name(Lang::En),
            "Launch room"
        );
        assert!(s.set_chat_remark(&id, Some("   ".into())));
        assert_eq!(
            s.active_chat().unwrap().display_name(Lang::En),
            "Q3 Launch Prep"
        );
        s.active_chat_mut().unwrap().mentions = 2;
        assert!(s.select_chat("linxia"));
        assert_eq!(s.active_account().chat("launch").unwrap().mentions, 2);
        assert!(s.select_chat("launch"));
        assert_eq!(s.active_chat().unwrap().mentions, 0);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn search_finds_cached_message_text_and_pinned_chats_sort_first() {
        let mut s = state();
        s.search = "never said that".into();
        assert!(s.visible_chat_indices().is_empty());
        s.search = "我自己".into();
        // Present in the local seed snippets? Use guaranteed message body text.
        s.search = "home page".into();
        assert_eq!(s.visible_chat_indices(), vec![3]); // Design review message
        s.search.clear();
        s.active_account_mut().chats[4].pinned = true; // Chen Mo
        let visible = s.visible_chat_indices();
        assert_eq!(visible[0], 0); // Launch stays first
        assert_eq!(visible[1], 4); // Newly pinned rises to the top group
    }

    #[test]
    fn tag_filters_and_unread_totals_work() {
        let mut s = state();
        for chat in &mut s.active_account_mut().chats {
            chat.tag = None;
        }
        assert_eq!(s.tag_summaries().len(), 0);
        assert!(s.set_chat_tag("launch", Some("工作".into())));
        assert!(s.set_chat_tag("linxia", Some("工作".into())));
        assert!(s.set_chat_tag("design", Some("客户".into())));
        s.active_account_mut().chat_mut("launch").unwrap().unread = 2;
        s.active_account_mut().chat_mut("linxia").unwrap().unread = 3;
        let summaries = s.tag_summaries();
        assert_eq!(summaries.len(), 2);
        let work = summaries
            .iter()
            .find(|(tag, _)| tag.zh == "工作")
            .expect("work tag");
        assert_eq!(work.1, 5);
        s.set_tag_filter(Some("工作".into()));
        let visible: Vec<_> = s
            .visible_chat_indices()
            .iter()
            .map(|&i| s.active_account().chats[i].id.clone())
            .collect();
        assert_eq!(visible.len(), 2);
        assert!(visible.contains(&"launch".to_string()));
        assert!(visible.contains(&"linxia".to_string()));
        s.set_filter(Filter::Unread);
        assert_eq!(s.visible_chat_indices().len(), 2);
        s.set_tag_filter(None);
        s.set_filter(Filter::All);
        s.set_kind_filter(Some(ChatKind::Group));
        assert!(s
            .visible_chat_indices()
            .iter()
            .all(|&i| s.active_account().chats[i].kind == ChatKind::Group));
        s.set_kind_filter(Some(ChatKind::Direct));
        assert!(s
            .visible_chat_indices()
            .iter()
            .all(|&i| s.active_account().chats[i].kind == ChatKind::Direct));
        s.set_kind_filter(None);
        assert_eq!(s.tag_summaries().len(), 2);
        assert!(s.set_chat_tag("launch", None));
        assert!(s.active_account().chat("launch").unwrap().tag.is_none());
    }

    #[test]
    fn chat_sources_display_edit_and_search() {
        let mut s = state();
        assert_eq!(s.active_account().chat("linxia").unwrap().source, "wechat");
        assert_eq!(s.active_account().chat("chenmo").unwrap().source, "whatsapp");
        assert_eq!(
            source_display_label("wechat", Lang::Zh),
            "微信".to_string()
        );
        assert_eq!(
            source_display_label("wechat", Lang::En),
            "WeChat".to_string()
        );
        assert_eq!(
            source_display_label("custom-crm", Lang::En),
            "custom-crm".to_string()
        );
        assert!(s.set_chat_source("launch", Some("  email  ".into())));
        assert_eq!(s.active_account().chat("launch").unwrap().source, "email");
        assert!(s.set_chat_source("launch", Some("   ".into())));
        assert_eq!(s.active_account().chat("launch").unwrap().source, "");
        assert!(s.set_chat_source("launch", Some("openai".into())));
        s.search = "openai".into();
        // The launch row itself now has the openai source.
        assert!(s.visible_chat_indices().contains(&0));
        // The agent chat still carries the seeded OpenAI source.
        assert!(s
            .visible_chat_indices()
            .iter()
            .any(|&i| s.active_account().chats[i].id == "xiaolan"));
    }

    #[test]
    fn filters_and_search_are_account_scoped() {
        let mut s = state();
        assert_eq!(s.visible_chat_indices().len(), 6);
        s.set_filter(Filter::Unread);
        let unread: Vec<_> = s
            .visible_chat_indices()
            .iter()
            .map(|&i| s.active_account().chats[i].id.as_str())
            .collect();
        assert_eq!(unread, vec!["xiaolan", "linxia"]);
        s.set_filter(Filter::Needs);
        assert_eq!(s.visible_chat_indices(), vec![0]);
        s.set_filter(Filter::All);
        s.search = "定价".into();
        // Matches the launch chat and Lin Xia's loaded pricing-page message.
        assert_eq!(s.visible_chat_indices(), vec![0, 2]);
        s.search = "小岚".into();
        assert_eq!(s.visible_chat_indices(), vec![0, 1]);
        s.search = "assistant".into();
        assert_eq!(s.visible_chat_indices(), vec![1]);
        s.search = "no-match".into();
        assert!(s.visible_chat_indices().is_empty());
        s.switch_account(1);
        assert!(s.search.is_empty());
        assert_eq!(s.visible_chat_indices().len(), 3);
    }

    #[test]
    fn sending_text_updates_preview_time_draft_and_clears_reply() {
        let mut s = state();
        s.set_draft("draft".into());
        assert!(s.set_reply_target("m1"));
        let sent = s.send_text("  sounds good  ").expect("sent");
        assert_eq!(sent.text, "sounds good");
        assert_eq!(sent.quote_chat_id.as_deref(), Some("m1"));
        assert!(sent.local_id.starts_with("local-launch-"));
        let chat = s.active_chat().unwrap();
        assert_eq!(chat.draft, "");
        assert_eq!(chat.reply_to, None);
        assert_eq!(chat.preview.zh, "sounds good");
        assert_eq!(chat.time.zh, "刚刚");
        let last = chat.messages.last().unwrap();
        assert_eq!(last.from, Sender::Me);
        assert_eq!(last.status, Some(MessageStatus::Sent));
        let quote = last.quote.as_ref().unwrap();
        assert_eq!(quote.reply_id.as_deref(), Some("m1"));
        assert!(quote.text.zh.starts_with("定价页的对比表"));
        assert!(s.send_text("   ").is_none());
    }

    #[test]
    fn real_account_send_starts_in_sending_state() {
        let mut s = state();
        let idx = s.add_real_account(
            RealAccount {
                endpoint: "https://im.example.com/".into(),
                user_id: "a@example.com".into(),
                token: "t".into(),
            },
            "Ada",
            "",
        );
        assert_eq!(idx, 2);
        assert_eq!(
            s.active_account().id,
            "https://im.example.com|a@example.com"
        );
        let key = s.active_account().id.clone();
        s.upsert_chat(
            &key,
            Chat {
                id: "topic_1".into(),
                topic_id: "topic_1".into(),
                name: L::same("Colleague"),
                kind: ChatKind::Direct,
                avatar: Avatar::Initials {
                    initials: L::same("C"),
                    hue: Hue::Ocean,
                },
                presence: L::same("online"),
                preview: L::same("hello"),
                time: L::same("10:00"),
                unread: 1,
                mentions: 0,
                muted: false,
                remark: None,
                source: String::new(),
                tag: None,
                pinned: false,
                thread: None,
                messages: vec![text_message(
                    "in1",
                    Sender::Them,
                    Some(L::same("Colleague")),
                    Hue::Ocean,
                    "10:00",
                    L::same("hello"),
                    None,
                )],
                draft: String::new(),
                reply_to: None,
                picker_for: None,
                members: 2,
            },
        );
        s.set_active_chat_by_id(&key, "topic_1");
        let sent = s.send_text("hi").unwrap();
        assert_eq!(sent.topic_id, "topic_1");
        assert_eq!(
            s.active_chat().unwrap().messages.last().unwrap().status,
            Some(MessageStatus::Sending)
        );
        // Re-adding the same endpoint/user focuses the existing account instead of duplicating.
        let before = s.accounts.len();
        s.add_real_account(
            RealAccount {
                endpoint: "https://im.example.com".into(),
                user_id: "a@example.com".into(),
                token: "t2".into(),
            },
            "Ada",
            "",
        );
        assert_eq!(s.accounts.len(), before);
    }

    #[test]
    fn reply_target_quote_recall_and_reaction_rules() {
        let mut s = state();
        assert!(s.set_reply_target("m1"));
        assert!(!s.set_reply_target("m6")); // recalled messages cannot be quoted
        assert!(!s.set_reply_target("nope"));
        s.clear_reply();
        assert_eq!(s.active_chat().unwrap().reply_to, None);

        assert!(!s.recall_message("m1")); // someone else's message
        assert!(!s.recall_message("m3")); // agent message
        let sent = s.send_text("to recall").unwrap();
        assert!(s.set_reply_target(&sent.local_id));
        assert!(s.toggle_reaction(&sent.local_id, ReactionKind::Like));
        assert!(s.recall_message(&sent.local_id));
        let recalled = s.active_chat().unwrap().message(&sent.local_id).unwrap();
        assert!(recalled.is_recalled());
        assert!(recalled.reactions.is_empty());
        assert!(recalled.quote.is_none());
        assert!(!s.toggle_reaction(&sent.local_id, ReactionKind::Like));
        assert_eq!(s.active_chat().unwrap().reply_to, None);
    }

    #[test]
    fn reactions_toggle_and_remove_at_zero() {
        let mut s = state();
        let before = s
            .active_chat()
            .unwrap()
            .message("m1")
            .unwrap()
            .reactions
            .clone();
        assert!(s.toggle_reaction("m1", ReactionKind::Like));
        let after = &s.active_chat().unwrap().message("m1").unwrap().reactions;
        let like = after.iter().find(|r| r.kind == ReactionKind::Like).unwrap();
        assert_eq!((like.count, like.mine), (before[0].count + 1, true));
        assert!(s.toggle_reaction("m1", ReactionKind::Like));
        let after = &s.active_chat().unwrap().message("m1").unwrap().reactions;
        assert_eq!(
            after
                .iter()
                .find(|r| r.kind == ReactionKind::Like)
                .unwrap()
                .count,
            before[0].count
        );
        assert!(s.toggle_reaction("m1", ReactionKind::Eye));
        assert!(s.toggle_reaction("m1", ReactionKind::Eye));
        let after = &s.active_chat().unwrap().message("m1").unwrap().reactions;
        assert!(!after.iter().any(|r| r.kind == ReactionKind::Eye));
        assert!(s.toggle_reaction("m1", ReactionKind::Check));
        assert!(!s.toggle_reaction("m6", ReactionKind::Check));
        assert!(!s.toggle_reaction("missing", ReactionKind::Check));
    }

    #[test]
    fn picker_belongs_to_one_message_and_closes_on_actions() {
        let mut s = state();
        s.toggle_picker("m1");
        assert_eq!(s.active_chat().unwrap().picker_for.as_deref(), Some("m1"));
        s.toggle_picker("m2");
        assert_eq!(s.active_chat().unwrap().picker_for.as_deref(), Some("m2"));
        s.toggle_picker("m2");
        assert_eq!(s.active_chat().unwrap().picker_for, None);
        s.toggle_picker("m1");
        s.toggle_reaction("m1", ReactionKind::Love);
        assert_eq!(s.active_chat().unwrap().picker_for, None);
    }

    #[test]
    fn approvals_resolve_once_and_update_aggregates() {
        let mut s = state();
        assert!(s.resolve_approval("m4", true));
        let card = match &s.active_chat().unwrap().message("m4").unwrap().kind {
            MessageKind::Approval(c) => c,
            _ => panic!("expected approval"),
        };
        assert_eq!(card.state, ApprovalState::Approved);
        assert!(!s.resolve_approval("m4", false));
        assert_eq!(s.active_account().pending_total(), 0);
        assert_eq!(s.visible_chat_indices().len(), 6);
        s.set_filter(Filter::Needs);
        assert!(s.visible_chat_indices().is_empty());
        s.set_filter(Filter::All);
        assert!(!s.resolve_approval("m1", true));
        // A second state can be denied.
        let mut fresh = state();
        assert!(fresh.resolve_approval("m4", false));
        assert_eq!(fresh.active_account().pending_total(), 0);
    }

    #[test]
    fn incoming_messages_create_or_update_chat_and_unread() {
        let mut s = state();
        let key = s.accounts[0].id.clone();
        // Active chat receives a message: no unread increment.
        s.push_incoming_text(
            &key,
            "launch",
            "林夏",
            "One more thing",
            "10:50",
            Hue::Clay,
            true,
        );
        let launch = s.accounts[0].chat("launch").unwrap();
        assert_eq!(launch.unread, 0);
        assert_eq!(
            launch
                .messages
                .last()
                .unwrap()
                .plain_text(Lang::En)
                .as_deref(),
            Some("One more thing")
        );
        // Background chat increments unread.
        s.push_incoming_text(&key, "design", "苏禾", "Updated", "10:51", Hue::Ocean, true);
        assert_eq!(s.accounts[0].chat("design").unwrap().unread, 1);
        // New chat is created and made active if the account had none.
        let other = s.accounts[1].id.clone();
        s.push_incoming_text(
            &other,
            "new_topic",
            "New person",
            "Hello",
            "11:00",
            Hue::Plum,
            true,
        );
        let acc = s.accounts.iter().find(|a| a.id == other).unwrap();
        assert!(acc.chat("new_topic").is_some());
        assert!(s.accounts[0].chat("missing").is_none());
    }

    #[test]
    fn replace_and_upsert_preserve_local_chat_state() {
        let mut s = state();
        let idx = s.add_real_account(
            RealAccount {
                endpoint: "http://local".into(),
                user_id: "u1".into(),
                token: "t".into(),
            },
            "User One",
            "",
        );
        let key = s.accounts[idx].id.clone();
        let make_chat = |id: &str, name: &str, unread: u32| Chat {
            id: id.into(),
            topic_id: id.into(),
            name: L::same(name),
            kind: ChatKind::Direct,
            avatar: Avatar::Initials {
                initials: L::same(name.chars().next().unwrap_or('?').to_string()),
                hue: Hue::Ocean,
            },
            presence: L::same(""),
            preview: L::same("preview"),
            time: L::same("10:00"),
            unread,
            mentions: 0,
            pinned: false,
            muted: false,
            remark: None,
            source: String::new(),
            tag: None,
            thread: None,
            messages: vec![],
            draft: String::new(),
            reply_to: None,
            picker_for: None,
            members: 2,
        };
        s.replace_chats(
            &key,
            vec![make_chat("a", "Alice", 2), make_chat("b", "Bob", 0)],
        );
        s.set_active_chat_by_id(&key, "a");
        s.accounts[idx].chat_mut("a").unwrap().draft = "unsent".into();
        s.replace_chats(
            &key,
            vec![make_chat("a", "Alice", 0), make_chat("c", "Carol", 1)],
        );
        assert_eq!(s.accounts[idx].active_chat.as_deref(), Some("a"));
        let a = s.accounts[idx].chat("a").unwrap();
        assert_eq!(a.draft, "unsent");
        assert_eq!(a.unread, 2);
        assert!(s.accounts[idx].chat("c").is_some());

        // Once a timeline is loaded, a later conversation summary must not overwrite
        // the fresher local preview/time derived from the actual messages.
        {
            let chat = s.accounts[idx].chat_mut("a").unwrap();
            chat.messages.push(text_message(
                "x",
                Sender::Them,
                Some(L::same("Alice")),
                Hue::Ocean,
                "12:00",
                L::same("fresh"),
                None,
            ));
            chat.preview = L::same("fresh");
            chat.time = L::same("12:00");
        }
        let mut stale = make_chat("a", "Alice", 0);
        stale.preview = L::same("stale");
        stale.time = L::same("09:00");
        s.replace_chats(&key, vec![stale]);
        let a = s.accounts[idx].chat("a").unwrap();
        assert_eq!(a.preview.zh, "fresh");
        assert_eq!(a.time.zh, "12:00");
        assert_eq!(a.messages.len(), 1);

        s.upsert_chat(&key, make_chat("a", "Alice Renamed", 0));
        assert_eq!(s.accounts[idx].chat("a").unwrap().name.zh, "Alice Renamed");
        assert_eq!(s.accounts[idx].chat("a").unwrap().draft, "unsent");
        s.select_chat("a");
        assert_eq!(s.accounts[idx].chat("a").unwrap().unread, 0);
    }

    #[test]
    fn conversation_sync_keeps_resolved_group_name() {
        let mut s = state();
        let idx = s.add_real_account(
            RealAccount {
                endpoint: "http://local".into(),
                user_id: "u1".into(),
                token: "t".into(),
            },
            "User",
            "",
        );
        let key = s.accounts[idx].id.clone();
        let snapshot = |name: &str, presence: &str| Chat {
            id: "topic_g".into(),
            topic_id: "topic_g".into(),
            name: L::same(name),
            kind: ChatKind::Group,
            avatar: Avatar::Initials {
                initials: L::same("G"),
                hue: Hue::Mint,
            },
            presence: L::same(presence),
            preview: L::same(""),
            time: L::same(""),
            unread: 0,
            mentions: 0,
            muted: false,
            remark: None,
            source: String::new(),
            tag: None,
            pinned: false,
            thread: None,
            messages: Vec::new(),
            draft: String::new(),
            reply_to: None,
            picker_for: None,
            members: 1,
        };
        s.replace_chats(&key, vec![snapshot("Group · topic_", "1 members")]);
        // TopicInfo resolution
        s.upsert_chat(
            &key,
            Chat {
                name: L::same("Launch Team"),
                presence: L::same("3 members"),
                members: 3,
                ..snapshot("Launch Team", "3 members")
            },
        );
        s.upsert_chat(&key, snapshot("Group · topic_", "1 members"));
        assert_eq!(
            s.accounts[idx].chat("topic_g").unwrap().name.zh,
            "Launch Team"
        );
        assert_eq!(s.accounts[idx].chat("topic_g").unwrap().members, 3);
        // Later conversation callback arrives with fallback name and old member count.
        s.replace_chats(&key, vec![snapshot("Group · topic_", "1 members")]);
        let chat = s.accounts[idx].chat("topic_g").unwrap();
        assert_eq!(chat.name.zh, "Launch Team");
        assert_eq!(chat.presence.zh, "3 members");
        assert_eq!(chat.members, 3);
    }

    #[test]
    fn account_add_remove_and_toggle_helpers() {
        let mut s = state();
        assert!(!s.remove_account(0)); // demo accounts are protected
        assert!(!s.remove_account(1));
        s.toggle_theme();
        assert_eq!(s.theme, ThemeMode::Dark);
        s.toggle_language();
        assert_eq!(s.lang, Lang::En);
        s.toggle_panel();
        assert!(!s.panel_open);
        s.panel_tab = PanelTab::Artifacts;
        s.switch_account(1);
        assert_eq!(s.panel_tab, PanelTab::Context);
        // Demo accounts are protected; a real account can be removed and the rail falls back.
        s.switch_account(0);
        s.add_real_account(
            RealAccount {
                endpoint: "http://local".into(),
                user_id: "u1".into(),
                token: "t".into(),
            },
            "User One",
            "",
        );
        assert_eq!(s.active_account, 2);
        assert!(s.remove_account(2));
        assert_eq!(s.accounts.len(), 2);
        assert_eq!(s.active_account, 1);
        assert_eq!(s.active_account().id, "demo-personal");
        assert_eq!(ThemeMode::from_code("dark"), ThemeMode::Dark);
        assert_eq!(ThemeMode::from_code("weird"), ThemeMode::Light);
        assert_eq!(ThemeMode::Dark.toggled(), ThemeMode::Light);
    }

    #[test]
    fn sending_image_and_voice_queues_local_messages() {
        let mut s = state();
        assert!(s.set_reply_target("m1"));
        let sent = s
            .send_image(PathBuf::from("/tmp/restsend-test.png"))
            .expect("image queued");
        assert!(sent.local_id.starts_with("local-img-launch-"));
        assert!(sent.quote_chat_id.is_some());
        let last = s.active_chat().unwrap().messages.last().unwrap();
        match &last.kind {
            MessageKind::Image(card) => {
                assert_eq!(
                    card.source,
                    ImageSource::File(PathBuf::from("/tmp/restsend-test.png"))
                );
            }
            _ => panic!("expected image"),
        }
        assert_eq!(last.status, Some(MessageStatus::Sent));
        assert_eq!(s.active_chat().unwrap().preview.zh, "[图片]");
        assert_eq!(s.active_chat().unwrap().reply_to, None);

        let sent = s
            .send_voice(PathBuf::from("/tmp/voice.wav"), 7, vec![0.5; 30])
            .expect("voice queued");
        assert!(sent.local_id.starts_with("local-voice-launch-"));
        let last = s.active_chat().unwrap().messages.last().unwrap();
        match &last.kind {
            MessageKind::Voice(card) => {
                assert_eq!(card.duration_secs, 7);
                assert_eq!(card.waveform.len(), 30);
            }
            _ => panic!("expected voice"),
        }
        assert_eq!(s.active_chat().unwrap().preview.zh, "[语音]");

        // A real account leaves both messages in Sending state for the service bridge.
        s.add_real_account(
            RealAccount {
                endpoint: "http://local".into(),
                user_id: "voice@example.com".into(),
                token: "t".into(),
            },
            "Voice",
            "",
        );
        let key = s.active_account().id.clone();
        s.upsert_chat(
            &key,
            Chat {
                id: "t1".into(),
                topic_id: "t1".into(),
                name: L::same("Voice"),
                kind: ChatKind::Direct,
                avatar: Avatar::Initials {
                    initials: L::same("V"),
                    hue: Hue::Ocean,
                },
                presence: L::same(""),
                preview: L::same(""),
                time: L::same(""),
                unread: 0,
                mentions: 0,
                muted: false,
                remark: None,
                source: String::new(),
                tag: None,
                pinned: false,
                thread: None,
                messages: Vec::new(),
                draft: String::new(),
                reply_to: None,
                picker_for: None,
                members: 2,
            },
        );
        s.set_active_chat_by_id(&key, "t1");
        let sent = s.send_image(PathBuf::from("/tmp/real.png")).unwrap();
        assert_eq!(
            s.active_chat()
                .unwrap()
                .message(&sent.local_id)
                .unwrap()
                .status,
            Some(MessageStatus::Sending)
        );
    }

    #[test]
    fn reaction_keys_round_trip_and_labels_exist() {
        for kind in ReactionKind::ALL {
            assert_eq!(ReactionKind::from_key(kind.key()), Some(kind));
            assert!(!kind.label(Lang::Zh).is_empty());
            assert!(!kind.label(Lang::En).is_empty());
        }
        assert_eq!(ReactionKind::from_key("nope"), None);
        assert_eq!(Hue::from_seed("a"), Hue::from_seed("a"));
    }
}

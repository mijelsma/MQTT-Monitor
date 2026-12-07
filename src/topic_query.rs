#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "apple", derive(uniffi::Enum))]
pub enum SearchScope {
    Topic,
    PayloadPreview,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "apple", derive(uniffi::Enum))]
pub enum MatchMode {
    Phrase,
    AllWords,
    AnyWord,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "apple", derive(uniffi::Record))]
pub struct BrowserOptions {
    pub scope: SearchScope,
    pub match_mode: MatchMode,
    pub expand_all: bool,
}

impl Default for BrowserOptions {
    fn default() -> Self {
        Self {
            scope: SearchScope::Topic,
            match_mode: MatchMode::Phrase,
            expand_all: false,
        }
    }
}

pub(crate) struct TopicQuery {
    terms: Vec<String>,
    options: BrowserOptions,
}

impl TopicQuery {
    pub(crate) fn new(query: &str, options: BrowserOptions) -> Option<Self> {
        let query = query.trim();
        if query.is_empty() {
            return None;
        }
        let terms = match options.match_mode {
            MatchMode::Phrase => vec![query.to_lowercase()],
            _ => query.split_whitespace().map(str::to_lowercase).collect(),
        };
        Some(Self { terms, options })
    }

    pub(crate) fn includes_preview(&self) -> bool {
        self.options.scope != SearchScope::Topic
    }

    pub(crate) fn matches(&self, topic: &str, preview: Option<&str>) -> bool {
        let topic =
            (self.options.scope != SearchScope::PayloadPreview).then(|| topic.to_lowercase());
        let preview = preview.map(str::to_lowercase);
        let contains = |term: &String| {
            topic.as_ref().is_some_and(|text| text.contains(term))
                || preview.as_ref().is_some_and(|text| text.contains(term))
        };
        match self.options.match_mode {
            MatchMode::AnyWord => self.terms.iter().any(contains),
            _ => self.terms.iter().all(contains),
        }
    }
}

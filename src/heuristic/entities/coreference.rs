mod epithets;
mod narration;
mod reporters;

use crate::heuristic::context::Context;
use crate::heuristic::dialogue::quotes::{Carry, QuoteMap, Scanned};
use crate::heuristic::entities::kinds::{self, Kind};
use crate::heuristic::entities::register::{self, PronounClass, Register};
use crate::heuristic::entities::{self, EntityCandidate, Pronoun};
use crate::heuristic::pack::{among, lists, LanguagePack};
use crate::heuristic::relations::{self, Scope, Stance};
use crate::heuristic::words::WordTable;
use crate::heuristic::{dialogue, entities::identities, segment};
use crate::text::unique;
use crate::types::{CharacterProfile, FamilyLink, Gender, Options};
use crate::Result;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(crate) struct Sentence<'a> {
    pub text: &'a str,
    pub start: usize,
    pub quotes: QuoteMap,
    pub opened: bool,
    pub paragraph_start: bool,
    /// In a paragraph of speech that opens with a dash and has no quotation marks.
    pub dashed: bool,
    pub(crate) blank_line: bool,
    pub(crate) named: Vec<EntityCandidate>,
    pub(crate) pronouns: Vec<Pronoun>,
    described: Vec<PersonDescription>,
    definitions: Vec<[usize; 2]>,
    descriptions: Vec<EntityCandidate>,
}

/// Words such as “the old man” or “a nurse”.
struct PersonDescription {
    span: [usize; 2],
    definite: bool,
    /// Lowercase, with “the” for any article.
    key: String,
    noun: &'static str,
}

/// Marks that open a paragraph of speech in books without quotation marks.
const DASHES: &[&str] = &["--", "—", "–"];
pub(crate) struct ReportedSpeaker {
    pub profile: CharacterProfile,
    pub mentions: Vec<(usize, EntityCandidate)>,
}

pub(crate) struct Document<'a> {
    pub sentences: Vec<Sentence<'a>>,
    pub(crate) single_quotes: Vec<[usize; 2]>,
    pub register: Register,
    narrator: Option<String>,
    cast: BTreeSet<String>,
    aliases: BTreeMap<String, BTreeSet<String>>,
    descriptions: BTreeMap<String, BTreeSet<String>>,
    /// Where each description too general to last was tied to someone, such as “the man”.
    general: BTreeMap<String, Vec<usize>>,
    roles: BTreeMap<(String, &'static str), BTreeSet<String>>,
    distinct_titles: BTreeMap<String, BTreeSet<String>>,
    pub(crate) speech_verbs: &'static [&'static str],
}

impl<'a> Document<'a> {
    pub fn read(
        words: &WordTable<'a>,
        opts: &Options,
        pack: &LanguagePack,
        context: &Context,
        revise_identities: bool,
    ) -> Result<Self> {
        let text = words.text();
        let aliases = &opts.aliases;
        let mut document = Self {
            sentences: Vec::new(),
            single_quotes: if revise_identities {
                crate::heuristic::dialogue::resolver::single_quote_spans(text).collect()
            } else {
                Vec::new()
            },
            register: context.register().clone(),
            narrator: context.narrator().map(str::to_string),
            cast: opts.cast.iter().map(|member| member.id.clone()).collect(),
            aliases: BTreeMap::new(),
            descriptions: BTreeMap::new(),
            general: BTreeMap::new(),
            roles: BTreeMap::new(),
            distinct_titles: BTreeMap::new(),
            speech_verbs: pack.speech_verbs,
        };
        let mut carry = Carry::new(text, pack);
        let mut dashed = false;
        for (sentence, start) in segment::split_sentences(text, pack) {
            context.proceed()?;
            let Scanned {
                quotes,
                opened,
                paragraph_start,
                breaks,
            } = carry.scan(text, sentence, start, pack);
            if paragraph_start {
                dashed = DASHES
                    .iter()
                    .any(|dash| sentence.trim_start().starts_with(dash));
            }
            document.sentences.push(Sentence {
                text: sentence,
                start,
                named: Vec::new(),
                pronouns: Vec::new(),
                described: Vec::new(),
                quotes,
                opened,
                paragraph_start,
                dashed,
                blank_line: breaks >= 2,
                definitions: Vec::new(),
                descriptions: Vec::new(),
            });
        }
        let read =
            crate::parallel::ranges(document.sentences.len(), context.threads(text), |range| {
                let read = |Sentence {
                                text: sentence,
                                start,
                                quotes,
                                ..
                            }: &Sentence<'a>| {
                    context.proceed()?;
                    let named = if segment::is_heading(text, sentence, *start, pack) {
                        Vec::new()
                    } else {
                        entities::named_mentions(sentence, aliases, pack, quotes)
                    };
                    let pronouns = entities::extract_pronouns(sentence, pack);
                    Ok((named, pronouns, person_descriptions(sentence, pack)))
                };
                document.sentences[range]
                    .iter()
                    .map(read)
                    .collect::<Result<Vec<_>>>()
            })?;
        for (sentence, read) in document
            .sentences
            .iter_mut()
            .zip(read.into_iter().flatten())
        {
            (sentence.named, sentence.pronouns, sentence.described) = read;
        }
        super::names::settle_capitals(&mut document.sentences, words, opts, pack);
        super::names::separate_wives(&mut document.sentences, opts, pack);
        document.observe_names(pack);
        context.proceed()?;
        let mut redirects = name_aliases(
            &document.sentences,
            &document.register,
            aliases,
            pack,
            words,
            revise_identities.then_some(&mut document.distinct_titles),
        );
        if revise_identities {
            crate::heuristic::dialogue::resolver::asserted_aliases(
                &document.sentences,
                &mut redirects,
                opts,
            );
        }
        if !opts.cast.is_empty() || !opts.separate.is_empty() {
            let mut forms: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for m in document.sentences.iter().flat_map(|s| &s.named) {
                let own = forms.entry(m.normalized.clone()).or_default();
                own.insert(identities::form(&m.text));
                own.insert(identities::form(&m.normalized));
            }
            identities::constrain_redirects(&mut redirects, &forms, opts);
        }
        if !redirects.is_empty() {
            for mention in document.sentences.iter_mut().flat_map(|s| &mut s.named) {
                if let Some(id) = redirects.get(&mention.normalized) {
                    mention.normalized.clone_from(id);
                }
            }
            document.register = context.register().clone();
            document.observe_names(pack);
        }
        // A given cast that lists the narrator says who “I” is, not that nobody is.
        if revise_identities
            && opts.cast.iter().any(|member| member.id == "narrator")
            && narration::sustained_first_person(&document.sentences, &document.single_quotes, pack)
        {
            document.narrator = Some("narrator".to_string());
        }
        if document.narrator.is_none() {
            let introduced = narrator_introductions(&document.sentences, &document.single_quotes);
            document.narrator = unique(introduced.iter().copied())
                .map(str::to_string)
                .or_else(|| dialogue::infer_narrator(&document.sentences, pack))
                .or_else(|| {
                    (revise_identities
                        && opts.cast.is_empty()
                        && introduced.is_empty()
                        && !document
                            .sentences
                            .iter()
                            .flat_map(|s| &s.named)
                            .any(|m| m.normalized == "narrator")
                        && narration::sustained_first_person(
                            &document.sentences,
                            &document.single_quotes,
                            pack,
                        ))
                    .then(|| "narrator".to_string())
                });
        }
        context.proceed()?;
        document.learn_descriptions(pack, words);
        Ok(document)
    }

    /// The one character known to hold this role in someone's family.
    fn relative(&self, name: &str, role: &'static str) -> Option<&String> {
        self.roles
            .get(&(name.to_string(), role))
            .and_then(|names| unique(names.iter()))
    }

    /// The narrator's “I” and “me” in a sentence of the narration.
    fn narrated(&self, sentence: &Sentence<'_>, pack: &LanguagePack) -> Vec<EntityCandidate> {
        let Some(narrator) = &self.narrator else {
            return Vec::new();
        };
        if sentence.dashed {
            return Vec::new();
        }
        narration::mentions(&self.single_quotes, sentence, pack, narrator)
    }

    fn observe_names(&mut self, pack: &LanguagePack) {
        for sentence in &self.sentences {
            let named: Vec<_> = sentence.named.iter().filter(|m| !m.quoted).collect();
            let pronouns: Vec<_> = sentence
                .pronouns
                .iter()
                .filter(|p| !sentence.quotes.inside(p.start))
                .map(|p| (p.text, p.start))
                .collect();
            self.register
                .observe(sentence.text, &named, &pronouns, pack);
        }
    }

    fn learn_descriptions(&mut self, pack: &LanguagePack, words: &WordTable<'_>) {
        let mut genders = BTreeSet::new();
        let mut denied = BTreeSet::new();
        let candidate_names: BTreeSet<_> = self
            .sentences
            .iter()
            .flat_map(|sentence| {
                sentence
                    .named
                    .iter()
                    .map(|mention| mention.normalized.as_str())
            })
            .collect();
        let common_names = words.common(candidate_names.into_iter());
        let narrated: Vec<_> = self
            .sentences
            .iter()
            .map(|sentence| match sentence.named.is_empty() {
                true => Vec::new(),
                false => self.narrated(sentence, pack),
            })
            .collect();
        for (sentence, narrated) in self.sentences.iter_mut().zip(narrated) {
            for m in &sentence.named {
                let role_description = m
                    .text
                    .split_whitespace()
                    .last()
                    .map(|word| {
                        word.trim_matches(|ch: char| !ch.is_alphabetic())
                            .to_lowercase()
                    })
                    .is_some_and(|word| is_family_role(&word) || role_gender(&word).is_some());
                if role_description
                    || self.cast.contains(&m.normalized)
                    || (is_character_profile_candidate(sentence.text, m, &self.register, pack)
                        && !common_names.contains(&m.normalized))
                {
                    let alias = entities::surface(&sentence.text[m.start..m.end]);
                    let aliases = self.aliases.entry(m.normalized.clone()).or_default();
                    if !aliases.contains(alias.as_ref()) {
                        aliases.insert(alias.into_owned());
                    }
                }
            }
            if sentence.named.is_empty() {
                continue;
            }
            for description in &sentence.described {
                let PersonDescription {
                    span: [start, end],
                    key,
                    noun,
                    ..
                } = description;
                let (start, end) = (*start, *end);
                let name = sentence.named.iter().find(|name| {
                    is_possible_person(sentence.text, name, &self.register, pack)
                        && role_gender_agrees(&self.register, &name.normalized, noun)
                        && describes(sentence, [start, end], name, pack)
                });
                if let Some(name) = name {
                    self.descriptions
                        .entry(key.clone())
                        .or_default()
                        .insert(name.normalized.clone());
                    if is_general(key) {
                        self.general
                            .entry(key.clone())
                            .or_default()
                            .push(sentence.start);
                    }
                    sentence.definitions.push([start, end]);
                    sentence.descriptions.push(description_mention(
                        sentence,
                        start,
                        end,
                        &name.normalized,
                    ));
                    if let Some(gender) = role_gender(noun) {
                        genders.insert((name.normalized.clone(), gender));
                    }
                }
            }
            let mut names = Cow::Borrowed(sentence.named.as_slice());
            if !narrated.is_empty() {
                let names = names.to_mut();
                names.extend(narrated);
                names.sort_by_key(|m| m.start);
            }
            let scope = Scope {
                weighed: false,
                ordinary: &BTreeMap::new(),
                register: &self.register,
                quotes: &sentence.quotes,
            };
            let unmapped = BTreeMap::new();
            for relation in
                relations::extract_relations(sentence.text, &names, &unmapped, pack, &scope)
            {
                let Some(role) = relation.role else { continue };
                let [start, end] = relation.span;
                if names
                    .iter()
                    .filter(|m| m.start >= start && m.end <= end)
                    .any(|m| {
                        !is_possible_person(sentence.text, m, &self.register, pack)
                            || relations::opens_possessive(sentence.text, end, pack)
                    })
                {
                    continue;
                }
                if !role_gender_agrees(&self.register, &relation.subject, role) {
                    continue;
                }
                sentence.definitions.push(relation.span);
                let reciprocal = relation.rule.starts_with("plural-")
                    && is_family_role(role)
                    && role_gender_agrees(&self.register, &relation.object, role);
                if reciprocal {
                    let reverse = (relation.subject.clone(), role);
                    if relation.stance == Stance::Asserted {
                        self.roles
                            .entry(reverse)
                            .or_default()
                            .insert(relation.object.clone());
                    } else if relation.stance == Stance::Denied {
                        denied.insert((reverse, relation.object.clone()));
                    }
                }
                let key = (relation.object, role);
                if relation.stance == Stance::Asserted {
                    if let Some([start, end]) =
                        role_phrase(sentence.text, &names, &key.0, role, relation.span, pack)
                    {
                        sentence.descriptions.push(description_mention(
                            sentence,
                            start,
                            end,
                            &relation.subject,
                        ));
                    }
                    self.roles.entry(key).or_default().insert(relation.subject);
                } else if relation.stance == Stance::Denied {
                    denied.insert((key, relation.subject));
                }
            }
        }
        for (key, name) in &denied {
            if let Some(names) = self.roles.get_mut(key) {
                names.remove(name);
            }
        }
        for ((_, role), names) in &self.roles {
            if let Some(gender) = role_gender(role) {
                genders.extend(names.iter().cloned().map(|name| (name, gender)));
            }
        }
        for (name, gender) in genders {
            if self
                .register
                .gender(&name)
                .map_or(true, |evidence| evidence == gender)
            {
                self.register.observe_role(&name, gender);
            }
        }
        let mut inverses = Vec::new();
        for ((owner, role), names) in &self.roles {
            if let Some(inverse) = inverse_role(role, self.register.gender(owner)) {
                for name in names {
                    inverses.push(((name.clone(), inverse), owner.clone()));
                }
            }
        }
        for (key, person) in inverses {
            if !denied.contains(&(key.clone(), person.clone())) {
                self.roles.entry(key).or_default().insert(person);
            }
        }
    }

    fn surfaces(&self, id: &str) -> Vec<String> {
        let forms: BTreeSet<_> = self
            .sentences
            .iter()
            .flat_map(|sentence| {
                sentence
                    .named
                    .iter()
                    .filter(|m| !m.pronoun && m.normalized == id)
                    .map(|m| entities::surface(&sentence.text[m.start..m.end]))
            })
            .collect();
        forms.into_iter().map(|form| form.into_owned()).collect()
    }

    pub fn characters(&self) -> Vec<CharacterProfile> {
        let mut profiles: BTreeMap<_, _> = self
            .aliases
            .iter()
            .map(|(id, aliases)| {
                (
                    id.as_str(),
                    CharacterProfile {
                        id: id.clone(),
                        aliases: aliases.iter().cloned().collect(),
                        gender: None,
                        family: Vec::new(),
                    },
                )
            })
            .collect();
        if let Some(id) = self.narrator.as_deref() {
            // A first-person narrator is often named only when others address
            // them, so the quoted forms that identified the narrator are its aliases.
            profiles.entry(id).or_insert_with(|| CharacterProfile {
                id: id.to_string(),
                aliases: self.surfaces(id),
                gender: None,
                family: Vec::new(),
            });
        }
        for name in self.roles.values().flatten() {
            profiles
                .entry(name.as_str())
                .or_insert_with(|| CharacterProfile {
                    id: name.clone(),
                    aliases: Vec::new(),
                    gender: None,
                    family: Vec::new(),
                });
        }
        for (description, names) in self.descriptions.iter().filter(|(key, _)| !is_general(key)) {
            if let Some(profile) =
                unique(names.iter()).and_then(|name| profiles.get_mut(name.as_str()))
            {
                profile.aliases.push(description.clone());
            }
        }
        for ((relative, role), names) in &self.roles {
            if !is_family_role(role) {
                continue;
            }
            for name in names {
                if let Some(profile) = profiles.get_mut(name.as_str()) {
                    profile.family.push(FamilyLink {
                        role: (*role).to_string(),
                        relative: relative.clone(),
                    });
                }
            }
        }
        for profile in profiles.values_mut() {
            profile.gender = self
                .register
                .character_gender(&profile.id, &profile.aliases);
        }
        profiles.into_values().collect()
    }

    pub(crate) fn title_distinguishes(&self, title: &str, full: &str) -> bool {
        self.distinct_titles
            .get(title)
            .is_some_and(|ids| ids.contains(full))
    }

    pub(crate) fn narrator(&self) -> Option<&str> {
        self.narrator.as_deref()
    }

    pub(crate) fn description_options<'s>(
        &'s self,
        sentence: &'s Sentence<'_>,
    ) -> impl Iterator<Item = ([usize; 2], &'s BTreeSet<String>)> + 's {
        sentence
            .described
            .iter()
            .filter(|d| d.definite)
            .filter_map(move |d| {
                let owners = self.descriptions.get(&d.key)?;
                (owners.len() > 1).then_some((d.span, owners))
            })
    }

    pub(crate) fn has_ambiguous_descriptions(&self) -> bool {
        self.descriptions.values().any(|owners| owners.len() > 1)
    }

    pub(crate) fn described_reporters(
        &self,
        mentions: &[Vec<EntityCandidate>],
        pack: &LanguagePack,
    ) -> Vec<ReportedSpeaker> {
        let mut descriptions: BTreeMap<String, Option<ReportedSpeaker>> = BTreeMap::new();
        let mut paragraph = 0;
        for (i, (sentence, mentions)) in self.sentences.iter().zip(mentions).enumerate() {
            if sentence.paragraph_start {
                paragraph = i;
            }
            for description in &sentence.described {
                let PersonDescription {
                    span: [start, end],
                    definite,
                    key,
                    noun,
                } = description;
                let (start, end) = (*start, *end);
                if sentence.quotes.inside(start) || self.descriptions.contains_key(key) {
                    continue;
                }
                let group = descriptions.entry(key.clone()).or_insert_with(|| {
                    Some(ReportedSpeaker {
                        profile: CharacterProfile {
                            id: key.clone(),
                            aliases: Vec::new(),
                            gender: role_gender(noun),
                            family: Vec::new(),
                        },
                        mentions: Vec::new(),
                    })
                });
                let Some(speaker) = group else { continue };
                if speaker
                    .mentions
                    .first()
                    .is_some_and(|(first, _)| *first < paragraph || !*definite)
                    || overlaps(mentions, start, end)
                    || !dialogue::names_quoted_speaker(
                        sentence.text,
                        [start, end],
                        &sentence.quotes,
                        pack,
                    )
                {
                    *group = None;
                    continue;
                }
                let mention = description_mention(sentence, start, end, &speaker.profile.id);
                if !speaker.profile.aliases.contains(&mention.text) {
                    speaker.profile.aliases.push(mention.text.clone());
                }
                speaker.mentions.push((i, mention));
            }
        }
        descriptions.into_values().flatten().collect()
    }

    pub fn mentions(
        &self,
        sentence: &Sentence<'_>,
        recent: &mut Recent,
        pack: &LanguagePack,
    ) -> Vec<EntityCandidate> {
        recent.start(sentence);
        let mut mentions = sentence.named.clone();
        mentions.extend(
            self.narrated(sentence, pack)
                .into_iter()
                .filter(|m| !overlaps(&sentence.named, m.start, m.end)),
        );
        self.resolve_descriptions(sentence, &mut mentions);
        for pronoun in &sentence.pronouns {
            if sentence.quotes.inside(pronoun.start)
                || overlaps(&mentions, pronoun.start, pronoun.end)
            {
                continue;
            }
            if let Some(name) = self.antecedent(sentence, pronoun, &mentions, recent, pack) {
                mentions.push(pronoun.mention(name));
            }
        }
        self.resolve_roles(sentence, &mut mentions, pack);
        mentions.sort_by_key(|m| m.start);
        recent.push(entities::carried_referents(sentence.text, &mentions, pack));
        mentions
    }

    fn antecedent<'b>(
        &'b self,
        sentence: &Sentence<'_>,
        pronoun: &Pronoun,
        mentions: &'b [EntityCandidate],
        recent: &'b Recent,
        pack: &LanguagePack,
    ) -> Option<&'b str> {
        let class = register::classify(pronoun.text, pack)?;
        let mut compatible = BTreeSet::new();
        let mut agreeing = BTreeSet::new();
        let possessive = pack.possessive_pronouns.contains(&pronoun.text);
        let speaker = if matches!(pronoun.text, "him" | "her")
            && sentence.text[pronoun.end..]
                .split_whitespace()
                .next()
                .is_some_and(|word| {
                    word.eq_ignore_ascii_case("about") || word.eq_ignore_ascii_case("that")
                }) {
            mentions
                .iter()
                .find(|m| {
                    m.end <= pronoun.start
                        && !m.quoted
                        && crate::heuristic::relations::knowledge::tell_verb(
                            sentence.text[m.end..pronoun.start].trim(),
                        )
                })
                .map(|m| m.normalized.as_str())
        } else {
            None
        };
        // Before a determiner, “her” is an object pronoun. Before a noun, it can mark possession.
        let object = matches!(pronoun.text, "him" | "them")
            || pronoun.text == "her"
                && sentence.text[pronoun.end..]
                    .split_whitespace()
                    .next()
                    .is_some_and(|word| {
                        pack.determiners.contains(&word) || pack.possessive_pronouns.contains(&word)
                    });
        let subject = object
            .then(|| {
                mentions.iter().rev().find(|m| {
                    m.end <= pronoun.start && {
                        let gap: Vec<&str> = sentence.text[m.end..pronoun.start]
                            .split_whitespace()
                            .collect();
                        (1..=2).contains(&gap.len())
                            && gap.iter().all(|w| w.chars().all(char::is_lowercase))
                    }
                })
            })
            .flatten()
            .map(|m| m.normalized.as_str());
        for m in mentions
            .iter()
            .filter(|m| m.end <= pronoun.start && !m.quoted)
        {
            if speaker == Some(m.normalized.as_str())
                || subject == Some(m.normalized.as_str())
                || (m.pronoun && !possessive)
                || relations::opens_possessive(sentence.text, m.end, pack)
                || !self.register.compatible(&m.normalized, class)
                || (class != PronounClass::Neuter
                    && !is_possible_person(sentence.text, m, &self.register, pack))
            {
                continue;
            }
            compatible.insert(m.normalized.as_str());
            if self.register.allows(pronoun.text, &m.normalized, pack) {
                agreeing.insert(m.normalized.as_str());
            }
        }
        if !agreeing.is_empty() {
            return unique(agreeing);
        }
        if compatible.len() > 1 {
            return None;
        }
        if !possessive && pack.subject_pronouns.contains(&pronoun.text) {
            if let Some(name) = unique(compatible).filter(|name| self.register.is_established(name))
            {
                return Some(name);
            }
        }
        let distance = if class == PronounClass::Neuter {
            usize::from(!sentence.blank_line)
        } else {
            RECENT_SENTENCES
        };
        for names in recent.sentences.iter().take(distance) {
            let mut matches = names.iter().map(String::as_str).filter(|name| {
                speaker != Some(*name)
                    && subject != Some(*name)
                    && self.register.allows(pronoun.text, name, pack)
            });
            if let Some(name) = matches.next() {
                return matches.next().is_none().then_some(name);
            }
        }
        None
    }

    fn resolve_descriptions(&self, sentence: &Sentence<'_>, mentions: &mut Vec<EntityCandidate>) {
        for description in sentence.described.iter().filter(|d| d.definite) {
            let [start, end] = description.span;
            let expired = self.general.get(&description.key).is_some_and(|defined| {
                !defined
                    .iter()
                    .any(|&at| at.abs_diff(sentence.start) <= GENERAL_REACH)
            });
            if expired || is_definition(sentence, start, end) || overlaps(mentions, start, end) {
                continue;
            }
            if let Some(name) = self
                .descriptions
                .get(&description.key)
                .and_then(|names| unique(names.iter()))
            {
                if !self.register.is_thing(name) {
                    mentions.push(description_mention(sentence, start, end, name));
                }
            }
        }
    }

    fn resolve_roles(
        &self,
        sentence: &Sentence<'_>,
        mentions: &mut Vec<EntityCandidate>,
        pack: &LanguagePack,
    ) {
        let mut descriptions = Vec::new();
        for owner in mentions.iter() {
            if owner.quoted {
                continue;
            }
            let mut name = &owner.normalized;
            let mut start = owner.start;
            let mut end = owner.end;
            let mut possessive = owner.pronoun && lists(pack.possessive_pronouns, &owner.text);
            loop {
                let from = if possessive {
                    end
                } else if let Some(len) =
                    relations::clitic_len(&sentence.text.as_bytes()[end..], pack)
                {
                    end + len
                } else {
                    break;
                };
                let Some((role, tail)) = description_head(sentence.text, from, pack, true) else {
                    break;
                };
                let Some(target) = self.relative(name, role) else {
                    break;
                };
                if is_definition(sentence, owner.start, tail)
                    || !sentence
                        .quotes
                        .contains_span(sentence.text, owner.start, tail)
                    || mentions
                        .iter()
                        .any(|m| m.start >= owner.end && m.start < tail)
                    || role_gender(role).is_some_and(|gender| {
                        self.register.gender(target).is_some_and(|g| g != gender)
                    })
                {
                    break;
                }
                end = tail;
                name = target;
                possessive = false;
            }
            while let Some((head, role)) = genitive_head(sentence.text, start, pack) {
                if is_definition(sentence, head, end)
                    || !sentence.quotes.contains_span(sentence.text, head, end)
                    || overlaps(mentions, head, start)
                {
                    break;
                }
                let Some(target) = self.relative(name, role) else {
                    break;
                };
                if !role_gender_agrees(&self.register, target, role) {
                    break;
                }
                start = head;
                name = target;
            }
            if start < owner.start || end > owner.end {
                descriptions.push(description_mention(sentence, start, end, name));
            }
        }
        mentions.retain(|m| !overlaps(&descriptions, m.start, m.end));
        mentions.extend(descriptions);
    }
}

const RECENT_SENTENCES: usize = 3;

#[derive(Default)]
pub(crate) struct Recent {
    sentences: VecDeque<Vec<String>>,
}

impl Recent {
    fn start(&mut self, sentence: &Sentence<'_>) {
        if sentence.paragraph_start {
            self.sentences.truncate(1);
        }
    }

    fn push(&mut self, names: Vec<String>) {
        self.sentences.push_front(names);
        self.sentences.truncate(RECENT_SENTENCES);
    }
}

impl Sentence<'_> {
    pub fn named(&self) -> &[EntityCandidate] {
        &self.named
    }

    pub fn descriptions(&self) -> &[EntityCandidate] {
        &self.descriptions
    }
}

fn narrator_introductions<'a>(
    sentences: &'a [Sentence<'_>],
    singles: &[[usize; 2]],
) -> BTreeSet<&'a str> {
    sentences
        .iter()
        .flat_map(|sentence| {
            sentence.named.iter().filter_map(|m| {
                let prefix = sentence.text[..m.start].trim();
                let tail = sentence.text[m.end..].trim();
                let told = !m.quoted
                    && !narration::inside_single_quote(singles, sentence.start + m.start)
                    && [".", "!"].contains(&tail);
                // I am an old sailor, said Brisbane, and as I have to cross the Atlantic ...
                let telling = !m.quoted
                    && !sentence.text.contains(['"', '\u{201C}', '\u{201D}'])
                    && !sentence.dashed
                    && tail.starts_with([',', ';'])
                    && prefix.starts_with("I ")
                    && prefix.ends_with(", said")
                    && tail.contains(" I ");
                // “My name is Cameron,” I said.
                let said = m.quoted
                    && tail
                        .strip_prefix([',', '.', '!'])
                        .and_then(|rest| rest.strip_prefix(['"', '\u{201D}', '\'', '\u{2019}']))
                        .is_some_and(|rest| rest.starts_with(" I "));
                let opened = |c: char| matches!(c, '"' | '\u{201C}' | '\u{2018}' | '.' | ',');
                let prefix = match said {
                    true => prefix.rsplit(opened).next().unwrap_or_default().trim(),
                    false => prefix,
                };
                (telling || (told || said) && among(&["my name is", "call me"], prefix))
                    .then_some(m.normalized.as_str())
            })
        })
        .collect()
}

fn overlaps(mentions: &[EntityCandidate], start: usize, end: usize) -> bool {
    mentions.iter().any(|m| start < m.end && m.start < end)
}

pub(crate) fn is_possible_person(
    text: &str,
    mention: &EntityCandidate,
    register: &Register,
    pack: &LanguagePack,
) -> bool {
    matches!(
        kinds::classify(text, mention, register, pack),
        Kind::Person | Kind::Unknown
    )
}

pub(crate) fn is_character_profile_candidate(
    text: &str,
    mention: &EntityCandidate,
    register: &Register,
    pack: &LanguagePack,
) -> bool {
    match kinds::classify(text, mention, register, pack) {
        Kind::Person => true,
        Kind::Unknown => {
            register.is_established(&mention.normalized)
                || mention.text.split_whitespace().count() > 1
                || super::given::is_given_name(&mention.normalized)
        }
        Kind::Place | Kind::Org | Kind::Thing => false,
    }
}

fn is_definition(sentence: &Sentence<'_>, start: usize, end: usize) -> bool {
    sentence
        .definitions
        .iter()
        .any(|&[a, b]| a <= start && end <= b)
}

fn description_mention(
    sentence: &Sentence<'_>,
    start: usize,
    end: usize,
    name: &str,
) -> EntityCandidate {
    EntityCandidate {
        start,
        end,
        normalized: name.to_string(),
        text: sentence.text[start..end].to_string(),
        quoted: sentence.quotes.inside(start),
        pronoun: false,
        supplied: None,
    }
}

fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(|c: char| !c.is_alphabetic() && c != '-')
        .filter(|word| !word.is_empty())
        .map(move |word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
}

fn person_descriptions(text: &str, pack: &LanguagePack) -> Vec<PersonDescription> {
    words(text)
        .filter_map(|(start, word)| {
            let definite = word.eq_ignore_ascii_case("the");
            if !definite && !word.eq_ignore_ascii_case("a") && !word.eq_ignore_ascii_case("an") {
                return None;
            }
            let (noun, end) = description_head(text, start + word.len(), pack, false)?;
            let key = std::iter::once("the".to_string())
                .chain(
                    text[start + word.len()..end]
                        .split_whitespace()
                        .map(str::to_lowercase),
                )
                .collect::<Vec<_>>()
                .join(" ");
            Some(PersonDescription {
                span: [start, end],
                definite,
                key,
                noun,
            })
        })
        .collect()
}

/// How far, in bytes, “the man” keeps meaning whoever it was last tied to: about two pages.
const GENERAL_REACH: usize = 4000;

/// Whether a description fits almost anyone, so it cannot name one person for a whole book.
fn is_general(key: &str) -> bool {
    matches!(
        key,
        "the man"
            | "the woman"
            | "the boy"
            | "the girl"
            | "the gentleman"
            | "the lady"
            | "the child"
            | "the stranger"
    )
}

fn description_head(
    text: &str,
    from: usize,
    pack: &LanguagePack,
    possessed: bool,
) -> Option<(&'static str, usize)> {
    let mut end = from;
    for (offset, word) in words(&text[from..]).take(4) {
        let at = from + offset;
        if at == end || !text[end..at].chars().all(char::is_whitespace) {
            return None;
        }
        end = at + word.len();
        if let Some((noun, _, _)) = pack
            .possessive_nouns
            .iter()
            .find(|(n, _, _)| word.eq_ignore_ascii_case(n))
        {
            return Some((noun, end));
        }
        if !possessed {
            const PERSON_NOUNS: &[&str] = &[
                "man",
                "woman",
                "boy",
                "girl",
                "gentleman",
                "lady",
                "child",
                "detective",
                "captain",
                "stranger",
                "sailor",
                "soldier",
                "nurse",
                "doctor",
                "teacher",
                "neighbor",
                "neighbour",
            ];
            if let Some(noun) = PERSON_NOUNS.iter().find(|n| word.eq_ignore_ascii_case(n)) {
                return Some((noun, end));
            }
        }
        if !lists(pack.appositive_modifiers, word)
            || pack
                .possessive_pronouns
                .iter()
                .chain(pack.determiners)
                .any(|m| word.eq_ignore_ascii_case(m))
        {
            return None;
        }
    }
    None
}

fn describes(
    sentence: &Sentence<'_>,
    [start, end]: [usize; 2],
    name: &EntityCandidate,
    pack: &LanguagePack,
) -> bool {
    let text = sentence.text;
    let (first, last, gap, trailing) = if name.end <= start {
        (name.start, end, &text[name.end..start], &text[end..])
    } else if end <= name.start {
        (start, name.end, &text[end..name.start], &text[name.end..])
    } else {
        return false;
    };
    if !sentence.quotes.contains_span(text, first, last)
        || relations::conditioned_before(text, first, pack)
        || text
            .trim_end_matches(crate::heuristic::dialogue::quotes::is_quote_mark)
            .ends_with('?')
    {
        return false;
    }
    // “Sir Hugh, the man.” addresses Sir Hugh.
    if name.end <= start
        && sentence.quotes.inside(name.start)
        && text[..name.start].ends_with(crate::heuristic::dialogue::quotes::is_speech_mark)
    {
        return false;
    }
    let tail = trailing.trim_start();
    let closes = tail.is_empty() || tail.starts_with([',', '.', ';', '!', '—', '"', '”']);
    closes
        && (gap.trim() == ","
            || text[start..end]
                .split_whitespace()
                .next()
                .is_some_and(|w| w.eq_ignore_ascii_case("the"))
                && lists(pack.possessive_copulas, gap.trim()))
}

fn role_phrase(
    text: &str,
    names: &[EntityCandidate],
    owner: &str,
    role: &str,
    [first, last]: [usize; 2],
    pack: &LanguagePack,
) -> Option<[usize; 2]> {
    for name in names
        .iter()
        .filter(|m| m.normalized == owner && m.start >= first && m.end <= last)
    {
        if let Some((start, title)) = genitive_head(text, name.start, pack) {
            if title == role && start >= first {
                return Some([start, name.end]);
            }
        }
        let start = if name.pronoun && lists(pack.possessive_pronouns, &name.text) {
            name.end
        } else if let Some(len) = relations::clitic_len(&text.as_bytes()[name.end..], pack) {
            name.end + len
        } else {
            continue;
        };
        if let Some((title, end)) = description_head(text, start, pack, true) {
            if title == role && end <= last {
                return Some([name.start, end]);
            }
        }
    }
    None
}

pub(super) fn is_family_role(role: &str) -> bool {
    const ROLES: &[&str] = &[
        "mother", "father", "sister", "brother", "daughter", "son", "wife", "husband", "widow",
        "cousin", "aunt", "uncle", "niece", "nephew", "twin", "fiance", "fiancee", "fiancé",
        "fiancée", "parent", "child", "sibling", "spouse",
    ];
    ROLES.contains(&role)
        || ["step", "grand", "god", "ex-"]
            .iter()
            .any(|prefix| role.starts_with(prefix))
        || role.ends_with("-in-law")
}

fn inverse_role(role: &str, gender: Option<Gender>) -> Option<&'static str> {
    let (feminine, masculine, neutral) = match role {
        "father" | "mother" => ("daughter", "son", "child"),
        "daughter" | "son" => ("mother", "father", "parent"),
        "sister" | "brother" => ("sister", "brother", "sibling"),
        "wife" | "husband" => ("wife", "husband", "spouse"),
        "aunt" | "uncle" => ("niece", "nephew", ""),
        "niece" | "nephew" => ("aunt", "uncle", ""),
        "twin" => return Some("twin"),
        "cousin" => return Some("cousin"),
        _ => return None,
    };
    let name = match gender {
        Some(Gender::Feminine) => feminine,
        Some(Gender::Masculine) => masculine,
        None => neutral,
    };
    (!name.is_empty()).then_some(name)
}

pub(crate) fn genitive_head(
    text: &str,
    start: usize,
    pack: &LanguagePack,
) -> Option<(usize, &'static str)> {
    let prefix = text[..start].trim_end();
    let (before, link) = prefix.rsplit_once(char::is_whitespace)?;
    if !pack.is_genitive_link(link) {
        return None;
    }
    let (before, noun) = before.trim_end().rsplit_once(char::is_whitespace)?;
    let (role, _, _) = pack
        .possessive_nouns
        .iter()
        .find(|(role, _, _)| noun.eq_ignore_ascii_case(role))?;
    let before = before.trim_end();
    let article = before.rsplit(|c: char| !c.is_alphabetic()).next()?;
    article
        .eq_ignore_ascii_case("the")
        .then(|| (before.len() - article.len(), *role))
}

pub(crate) fn role_gender(role: &str) -> Option<Gender> {
    let core = role
        .trim_start_matches("step")
        .trim_start_matches("grand")
        .trim_start_matches("god")
        .trim_start_matches("ex-")
        .trim_end_matches("-in-law");
    match core {
        "woman" | "girl" | "lady" | "mother" | "sister" | "daughter" | "wife" | "widow"
        | "aunt" | "niece" | "fiancee" => Some(Gender::Feminine),
        "man" | "boy" | "gentleman" | "father" | "brother" | "son" | "husband" | "uncle"
        | "nephew" => Some(Gender::Masculine),
        _ => None,
    }
}

pub(crate) fn role_gender_agrees(register: &Register, name: &str, role: &str) -> bool {
    role_gender(role)
        .zip(register.gender(name))
        .map_or(true, |(a, b)| a == b)
}

struct NameForm {
    first: String,
    last: String,
    full: bool,
    titled: bool,
    /// Mentions, and how many of them carry a title.
    uses: [usize; 2],
    explicit: bool,
    gender: Option<Gender>,
    sentences: Vec<usize>,
    established: bool,
    compound: bool,
}

impl NameForm {
    fn could_be(&self, other: &Self) -> bool {
        self.gender.zip(other.gender).map_or(true, |(a, b)| a == b)
            && !self
                .sentences
                .iter()
                .any(|i| other.sentences.binary_search(i).is_ok())
    }

    /// Whether this bare name is short for `full`. “Harriet Smith's intimacy” and “Harriet” in one
    /// sentence do not make two people when the full name mostly stands without the short one.
    fn shortens(&self, full: &Self) -> bool {
        let shared = self
            .sentences
            .iter()
            .filter(|i| full.sentences.binary_search(i).is_ok())
            .count();
        let agrees = self.gender.zip(full.gender).map_or(true, |(a, b)| a == b);
        self.could_be(full)
            || agrees && full.full && self.first == full.first && shared * 4 < full.sentences.len()
    }

    /// Whether prose that also calls this man by his given name keeps titling his full name.
    /// “Mr. John Knightley” is spelled out because “Mr. Knightley” is his brother.
    fn told_from_namesake(&self, given: Option<&Self>) -> bool {
        let [all, titled] = self.uses;
        titled >= 3
            && titled * 5 >= all
            && given.is_some_and(|given| !given.full && !given.titled && given.uses[0] >= 3)
    }
}

fn name_aliases(
    sentences: &[Sentence<'_>],
    register: &Register,
    aliases: &BTreeMap<String, String>,
    pack: &LanguagePack,
    words: &WordTable<'_>,
    mut distinct_titles: Option<&mut BTreeMap<String, BTreeSet<String>>>,
) -> BTreeMap<String, String> {
    let mut forms = BTreeMap::<&str, NameForm>::new();
    for (index, sentence) in sentences.iter().enumerate() {
        for m in &sentence.named {
            if !is_possible_person(sentence.text, m, register, pack) {
                continue;
            }
            if sentence.text[m.start..m.end]
                .bytes()
                .filter(|&b| b == b'\n')
                .nth(1)
                .is_some()
            {
                continue;
            }
            let explicit = aliases
                .get(&m.text)
                .or_else(|| aliases.get(&m.text.to_lowercase()))
                == Some(&m.normalized);
            let lowered = m.text.to_lowercase();
            let mut parts = lowered.split_whitespace().peekable();
            let mut titled = false;
            while parts.peek().is_some_and(|w| {
                pack.honorifics.contains(w) || pack.honorific_qualifiers.contains(w)
            }) {
                titled = true;
                parts.next();
            }
            let Some(first) = parts.next() else { continue };
            if pack.sentence_openers.contains(&first)
                || pack.appositive_modifiers.contains(&first)
                || matches!(
                    first,
                    "dearest" | "mild" | "chapter" | "volume" | "enter" | "exit"
                )
                || first.contains('-') && !titled
            {
                continue;
            }
            let rest: Vec<_> = parts.collect();
            if rest.iter().any(|w| pack.honorifics.contains(w))
                || !rest.is_empty() && super::names::is_wife(&m.normalized)
                || rest
                    .last()
                    .is_some_and(|last| super::names::is_lady(&[first, last]))
            {
                continue;
            }
            let last = rest.last().copied();
            let form = forms.entry(&m.normalized).or_insert_with(|| NameForm {
                first: first.to_string(),
                last: last.unwrap_or(first).to_string(),
                full: last.is_some(),
                titled: false,
                uses: [0; 2],
                explicit: false,
                gender: register.gender(&m.normalized),
                sentences: Vec::new(),
                established: register.is_established(&m.normalized),
                compound: rest
                    .iter()
                    .filter(|word| !pack.name_particles.contains(word))
                    .count()
                    > 1,
            });
            form.titled |= titled;
            form.uses[0] += 1;
            form.uses[1] += usize::from(titled);
            form.explicit |= explicit;
            if form.sentences.last() != Some(&index) {
                form.sentences.push(index);
            }
        }
    }
    let epithets = epithet_names(&forms, words);
    let mut full_by_last: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut first_count = BTreeMap::<&str, usize>::new();
    for (&name, form) in forms
        .iter()
        // “Monsieur Lorry” is a title and a surname, whether or not the pack lists the title.
        .filter(|(_, form)| {
            form.full
                && (!form.compound || form.titled)
                && !super::given::is_title(&form.first.to_lowercase())
        })
    {
        full_by_last.entry(&form.last).or_default().push(name);
        if distinct_titles.is_some() {
            *first_count.entry(&form.first).or_default() += 1;
        }
    }
    let mut titled_by_last = BTreeMap::new();
    for form in forms.values().filter(|form| form.titled && !form.full) {
        *titled_by_last
            .entry((form.last.as_str(), form.gender))
            .or_insert(0usize) += 1;
    }
    let mut redirects = BTreeMap::new();
    for (&name, form) in forms
        .iter()
        .filter(|(_, form)| form.titled && !form.full && !form.explicit)
    {
        if form.gender.is_none() || titled_by_last[&(form.last.as_str(), form.gender)] != 1 {
            continue;
        }
        let Some(candidates) = full_by_last.get(form.last.as_str()) else {
            continue;
        };
        let mut compatible = Vec::new();
        for &id in candidates {
            let full = &forms[id];
            // “Mrs. Hale” is not Charles Hale, even if a stray “she” made him look like a woman.
            let unlike = register
                .title_gender(name)
                .zip(
                    register
                        .title_gender(id)
                        .or_else(|| super::given::gender(id)),
                )
                .is_some_and(|(title, given)| title != given);
            if form.gender != full.gender || unlike {
                continue;
            }
            // A full name elsewhere does not merge distinct given-name and titled mentions in the same sentence.
            let distinct_given = first_count.get(full.first.as_str()) == Some(&1)
                && forms.get(full.first.as_str()).is_some_and(|given| {
                    !given.full
                        && !given.titled
                        && !given.explicit
                        && given.could_be(full)
                        && !given.could_be(form)
                });
            let namesake = full.told_from_namesake(forms.get(full.first.as_str()));
            // “Miss Adela” is how a younger sister is told from Miss Orrin, unless the text spells
            // out Adela Orrin often enough to be the principal one.
            let younger = name.starts_with("miss_")
                && forms
                    .get(format!("miss_{}", full.first).as_str())
                    .is_some_and(|sister| sister.uses[0] > 1)
                && full.uses[0] * super::variants::PROMINENT < form.uses[0];
            if distinct_given || namesake || younger || !form.could_be(full) {
                if let Some(distinct) = distinct_titles.as_deref_mut() {
                    distinct
                        .entry(name.to_string())
                        .or_default()
                        .insert(id.to_string());
                }
            } else {
                compatible.push(id);
            }
        }
        if let [target] = compatible.as_slice() {
            redirects.insert(name.to_string(), target.to_string());
        }
    }
    let titled_full_names: BTreeSet<_> = redirects.values().map(String::as_str).collect();
    let mut by_token: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (&name, form) in forms.iter().filter(|(name, form)| {
        form.titled
            || titled_full_names.contains(*name)
            || (form.full && form.established && form.sentences.len() > 1)
    }) {
        if epithets.contains(name) || super::names::tells_apart(&form.first) {
            continue;
        }
        let target = redirects.get(name).map_or(name, String::as_str);
        by_token.entry(&form.first).or_default().insert(target);
        by_token.entry(&form.last).or_default().insert(target);
    }
    // A full name seen once is too weak to claim a shorter one, but enough to dispute it when its
    // other half is a name in its own right: “Ash Mercer” beside “Rowan Mercer” and “Ash”.
    let mut rivals: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let stands_alone = |word: &str| {
        forms
            .get(word)
            .is_some_and(|lone| !lone.full && lone.established)
    };
    for (&name, form) in forms
        .iter()
        .filter(|(name, f)| f.full && !f.compound && !epithets.contains(*name))
    {
        let target = redirects.get(name).map_or(name, String::as_str);
        if stands_alone(&form.first) {
            rivals.entry(&form.last).or_default().insert(target);
        }
        if stands_alone(&form.last) {
            rivals.entry(&form.first).or_default().insert(target);
        }
    }
    let short = forms
        .iter()
        .filter(|(_, form)| !form.full && !form.titled && !form.explicit)
        .filter_map(|(&name, form)| {
            let target = unique(by_token.get(form.first.as_str())?.iter().copied())?;
            if rivals
                .get(form.first.as_str())
                .is_some_and(|ids| ids.iter().any(|&id| id != target))
            {
                return None;
            }
            // “Atherley” beside “Lady Atherley” or “Mrs. Atherley” is the man of the house.
            let full = &forms[target];
            let family = full.last == form.first && (!full.full || full.first != form.first);
            let lady = |id: &str| register.title_gender(id) == Some(Gender::Feminine);
            // Her title makes the surname look like a woman's wherever it stands.
            let hers = form.gender == Some(Gender::Feminine)
                && (form.uses[0] == 1 || !super::names::is_lady_of(target, name));
            if family
                && !hers
                && (!super::given::is_given_name(name) || super::names::is_lady_of(target, name))
                && (lady(target)
                    || redirects
                        .iter()
                        .any(|(from, to)| to == target && lady(from)))
            {
                return None;
            }
            // “Miss Kano Ume-ko” is Ume-ko of the house of Kano.
            if full.full && full.first == form.first && full.last.ends_with("-ko") {
                return None;
            }
            (name != target && form.shortens(full)).then(|| (name.to_string(), target.to_string()))
        })
        .collect::<Vec<_>>();
    redirects.extend(short);
    for name in epithets {
        let bare = &forms[name].last;
        let target = redirects.get(bare).unwrap_or(bare).clone();
        if forms[name].could_be(&forms[target.as_str()]) {
            redirects.insert(name.to_string(), target);
        }
    }
    redirects
}

/// Two-word names that qualify a name the text also uses alone: “Old John”, “Monsieur John”.
fn epithet_names<'f>(
    forms: &BTreeMap<&'f str, NameForm>,
    words: &WordTable<'_>,
) -> BTreeSet<&'f str> {
    let plain = |form: &NameForm| form.full && !form.compound && !form.titled && !form.explicit;
    forms
        .iter()
        .filter(|(_, form)| {
            plain(form)
                && !is_family_role(&form.first)
                && !matches!(
                    form.first.as_str(),
                    "uncle" | "aunt" | "cousin" | "saint" | "st"
                )
                && !forms.contains_key(form.first.as_str())
                && forms
                    .get(form.last.as_str())
                    .is_some_and(|bare| !bare.full && !bare.explicit)
                && super::names::common_prefix(words, &form.first, form.sentences.len())
        })
        .map(|(&name, _)| name)
        .collect()
}

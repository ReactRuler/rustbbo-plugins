//! The settings of the wired as the hotel sends them and as it wants them back.

use plugins::packets::Fields;
use plugins::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WiredKind {
    Trigger,
    Condition,
    Action,
    Addon,
    Selector,
    Variable,
}

impl WiredKind {
    pub const ALL: [Self; 6] = [Self::Trigger, Self::Condition, Self::Action, Self::Addon, Self::Selector, Self::Variable];

    pub fn of(class: &str) -> Option<Self> {
        const PREFIXES: [(&str, WiredKind); 9] = [
            ("wf_trg_", WiredKind::Trigger),
            ("wf_cnd_", WiredKind::Condition),
            ("wf_act_", WiredKind::Action),
            ("wf_xtra_", WiredKind::Addon),
            ("wf_slc_", WiredKind::Selector),
            ("wf_var_", WiredKind::Variable),
            ("wf_proto_trg_", WiredKind::Trigger),
            ("wf_proto_cnd_", WiredKind::Condition),
            ("wf_ltdproto_act_", WiredKind::Action),
        ];
        PREFIXES.iter().find(|(prefix, _)| class.starts_with(prefix)).map(|(_, kind)| *kind)
    }

    /// Whether it is one of the first wired, which are rare. The hotel may not show their settings.
    pub fn is_old(class: &str) -> bool {
        ["wf_proto_", "wf_ltdproto_"].iter().any(|prefix| class.starts_with(prefix))
    }

    pub fn shown_by(name: Incoming) -> Option<Self> {
        Some(match name {
            Incoming::WiredFurniTrigger => Self::Trigger,
            Incoming::WiredFurniCondition => Self::Condition,
            Incoming::WiredFurniAction => Self::Action,
            Incoming::WiredFurniAddon => Self::Addon,
            Incoming::WiredFurniSelector => Self::Selector,
            Incoming::WiredFurniVariable => Self::Variable,
            _ => return None,
        })
    }
}

/// What only one kind of wired has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Extra {
    #[default]
    None,
    Delay(i32),
    Quantifier(i32),
    Selector {
        filter: bool,
        inverse: bool,
    },
}

/// The settings of a wired, with the numbers of the furni of the room.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WiredSettings {
    pub id: i32,
    pub options: Vec<i32>,
    pub config: String,
    pub items: Vec<i32>,
    pub second_items: Vec<i32>,
    pub furni_sources: Vec<i32>,
    pub user_sources: Vec<i32>,
    pub variable_ids: Vec<String>,
    pub extra: Extra,
}

impl WiredSettings {
    /// What follows in the message is only for the window of the wired.
    pub fn read(kind: WiredKind, mut fields: Fields) -> Option<Self> {
        let (_most, items, second_items) = fields.take::<(i32, Vec<i32>, Vec<i32>)>()?;
        let (_type, id, config) = fields.take::<(i32, i32, String)>()?;
        let (options, variable_ids) = fields.take::<(Vec<i32>, Vec<String>)>()?;
        let (furni_sources, user_sources, _code) = fields.take::<(Vec<i32>, Vec<i32>, i32)>()?;
        let extra = match kind {
            WiredKind::Action => Extra::Delay(fields.take()?),
            WiredKind::Condition => Extra::Quantifier(fields.take()?),
            WiredKind::Selector => Extra::Selector { filter: fields.take()?, inverse: fields.take()? },
            WiredKind::Trigger | WiredKind::Addon | WiredKind::Variable => Extra::None,
        };
        Some(Self { id, options, config, items, second_items, furni_sources, user_sources, variable_ids, extra })
    }

    pub fn save(&self, kind: WiredKind) {
        let message = match kind {
            WiredKind::Trigger => Outgoing::UpdateTrigger,
            WiredKind::Condition => Outgoing::UpdateCondition,
            WiredKind::Action => Outgoing::UpdateAction,
            WiredKind::Addon => Outgoing::UpdateAddon,
            WiredKind::Selector => Outgoing::UpdateSelector,
            WiredKind::Variable => Outgoing::UpdateVariable,
        };
        let head = (self.id, &self.options, &self.config, &self.items);
        let tail = (&self.furni_sources, &self.user_sources, &self.variable_ids, &self.second_items);
        match self.extra {
            Extra::None => message.send((head, tail)),
            Extra::Delay(number) | Extra::Quantifier(number) => message.send((head, number, tail)),
            Extra::Selector { filter, inverse } => message.send((head, filter, inverse, tail)),
        }
    }
}

/// A variable of the wired of the room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    pub name: String,
    pub is_custom: bool,
}

const CUSTOM: i32 = 0;

fn read_variable(fields: &mut Fields) -> Option<Named> {
    let _hash = fields.take::<i32>()?;
    let (id, kind, name) = fields.take::<(String, i32, String)>()?;
    let _where = fields.take::<(i32, i32)>()?;
    let _flags = fields.take::<((bool, bool, bool, bool), (bool, bool, bool, bool), bool)>()?;
    if fields.take::<bool>()? {
        let _texts = fields.take::<Vec<(i32, String)>>()?;
        if fields.take::<bool>()? {
            let _other = fields.take::<String>()?;
        }
    }
    Some(Named { id, name, is_custom: kind == CUSTOM })
}

/// The variables of a message, and whether no more are coming.
pub fn read_variables(mut fields: Fields) -> Option<(Vec<Named>, bool)> {
    let (_hash, is_last, _gone) = fields.take::<(i32, bool, Vec<String>)>()?;
    let count = fields.take::<i32>()?;
    let all = (0..count).map(|_| read_variable(&mut fields)).collect::<Option<_>>()?;
    Some((all, is_last))
}

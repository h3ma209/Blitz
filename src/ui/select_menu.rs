//! Themed replacement for `<select>`: native popups ignore app CSS (macOS draws its own menu).
//!
//! Focus stays on the trigger button while the list is open (`aria-activedescendant`),
//! so all keyboard handling lives in one place.

use dioxus::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
    /// Consecutive options with the same group share one heading.
    pub group: Option<String>,
}

impl SelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            group: None,
        }
    }

    pub fn in_group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }
}

/// Index `delta` steps from `cur`, clamped to the list.
fn step(len: usize, cur: usize, delta: isize) -> usize {
    (cur as isize + delta).clamp(0, len.saturating_sub(1) as isize) as usize
}

/// Next option after `from` whose label starts with `ch`, wrapping around.
fn typeahead(options: &[SelectOption], from: usize, ch: char) -> Option<usize> {
    let ch = ch.to_lowercase().next()?;
    let len = options.len();
    (1..=len).map(|i| (from + i) % len).find(|&i| {
        options[i]
            .label
            .trim_start_matches(|c: char| !c.is_alphanumeric())
            .chars()
            .next()
            .and_then(|c| c.to_lowercase().next())
            == Some(ch)
    })
}

/// Place the list under (or over) the trigger inside the viewport. `position: fixed` is
/// relative to the nearest transformed / backdrop-filtered ancestor, so measure that origin.
const PLACE_JS: &str = r#"
let tries = 0;
const place = () => {
const t = document.getElementById(TRIGGER_ID), l = document.getElementById(LIST_ID);
if (!t || !l) {
  // The list may not be in the DOM yet; never leave it hidden for good.
  if (tries++ < 30) requestAnimationFrame(place);
  return;
}
{
  const r = t.getBoundingClientRect();
  l.style.left = '0px'; l.style.top = '0px'; l.style.maxHeight = '';
  const o = l.getBoundingClientRect();
  const vw = window.innerWidth, vh = window.innerHeight;
  const below = vh - r.bottom - 8, above = r.top - 8;
  const up = below < Math.min(l.scrollHeight, 200) && above > below;
  const maxH = Math.max(96, Math.min(320, up ? above : below));
  l.style.minWidth = r.width + 'px';
  l.style.maxHeight = maxH + 'px';
  const h = Math.min(l.scrollHeight, maxH);
  const top = up ? r.top - 4 - h : r.bottom + 4;
  const left = Math.max(8, Math.min(r.left, vw - l.offsetWidth - 8));
  l.style.left = (left - o.left) + 'px';
  l.style.top = (top - o.top) + 'px';
  l.style.visibility = 'visible';
  const a = l.querySelector('[aria-selected="true"]');
  if (a) a.scrollIntoView({ block: 'nearest' });
}
};
place();
"#;

fn scroll_into_view(id: String) {
    let id = serde_json::to_string(&id).unwrap_or_default();
    let _ = document::eval(&format!(
        "const e = document.getElementById({id}); if (e) e.scrollIntoView({{ block: 'nearest' }});"
    ));
}

#[component]
pub fn SelectMenu(
    value: String,
    options: Vec<SelectOption>,
    on_change: EventHandler<String>,
    /// Classes for the trigger button (sizing rules written for the old `<select>`).
    #[props(default)] class: String,
    #[props(default)] disabled: bool,
    #[props(default)] aria_label: Option<String>,
    #[props(default)] title: Option<String>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut active = use_signal(|| 0usize);
    let ids = use_hook(|| {
        let id = uuid::Uuid::new_v4().simple().to_string();
        (format!("sel-{id}"), format!("sel-{id}-list"))
    });
    let (trigger_id, list_id) = ids.clone();

    let selected = options.iter().position(|o| o.value == value);
    let label = selected
        .map(|i| options[i].label.clone())
        .unwrap_or_else(|| value.clone());
    let opt_id = {
        let list_id = list_id.clone();
        move |i: usize| format!("{list_id}-{i}")
    };

    let opts = options.clone();
    let place_js = PLACE_JS
        .replace("TRIGGER_ID", &serde_json::to_string(&trigger_id).unwrap_or_default())
        .replace("LIST_ID", &serde_json::to_string(&list_id).unwrap_or_default());
    let mut show = move |at: usize| {
        active.set(at);
        open.set(true);
    };
    let choose = move |i: usize| {
        open.set(false);
        if let Some(o) = opts.get(i) {
            on_change.call(o.value.clone());
        }
    };

    let key_opts = options.clone();
    let mut key_choose = choose.clone();
    let key_opt_id = opt_id.clone();
    let mut show_click = show;
    let onkeydown = move |evt: KeyboardEvent| {
        let len = key_opts.len();
        if len == 0 || disabled {
            return;
        }
        let cur = active();
        let mut move_to = |i: usize| {
            active.set(i);
            scroll_into_view(key_opt_id(i));
        };
        match evt.key() {
            Key::ArrowDown | Key::ArrowUp | Key::Enter if !open() => {
                evt.prevent_default();
                show(selected.unwrap_or(0));
            }
            Key::Character(c) if c == " " && !open() => {
                evt.prevent_default();
                show(selected.unwrap_or(0));
            }
            Key::Escape if open() => {
                // Close only the list, not the modal or page behind it.
                evt.prevent_default();
                evt.stop_propagation();
                open.set(false);
            }
            Key::Tab if open() => open.set(false),
            Key::ArrowDown => {
                evt.prevent_default();
                move_to(step(len, cur, 1));
            }
            Key::ArrowUp => {
                evt.prevent_default();
                move_to(step(len, cur, -1));
            }
            Key::Home if open() => {
                evt.prevent_default();
                move_to(0);
            }
            Key::End if open() => {
                evt.prevent_default();
                move_to(len - 1);
            }
            Key::PageDown if open() => {
                evt.prevent_default();
                move_to(step(len, cur, 8));
            }
            Key::PageUp if open() => {
                evt.prevent_default();
                move_to(step(len, cur, -8));
            }
            Key::Enter => {
                evt.prevent_default();
                key_choose(cur);
            }
            Key::Character(c) if c == " " => {
                evt.prevent_default();
                key_choose(cur);
            }
            Key::Character(c) => {
                let mods = evt.modifiers();
                if mods.meta() || mods.ctrl() || mods.alt() {
                    return;
                }
                let from = if open() { cur } else { selected.unwrap_or(0) };
                if let Some(i) = c.chars().next().and_then(|ch| typeahead(&key_opts, from, ch)) {
                    evt.prevent_default();
                    if open() {
                        move_to(i);
                    } else {
                        // Like a native select: typing while closed changes the value.
                        key_choose(i);
                    }
                }
            }
            _ => {}
        }
    };

    let is_open = open() && !disabled;
    let active_desc = if is_open { opt_id(active()) } else { String::new() };

    rsx! {
        div { class: "select-menu",
            button {
                id: "{trigger_id}",
                r#type: "button",
                class: "select-trigger {class}",
                disabled,
                title: title.clone(),
                aria_label: aria_label.clone(),
                aria_haspopup: "listbox",
                aria_expanded: "{is_open}",
                aria_controls: "{list_id}",
                aria_activedescendant: "{active_desc}",
                onclick: move |_| {
                    if open() {
                        open.set(false);
                    } else {
                        show_click(selected.unwrap_or(0));
                    }
                },
                onkeydown,
                span { class: "select-trigger-label", "{label}" }
                super::icons::ActionIcon { name: "chevron-down", size: 14, class: "select-trigger-caret".to_string() }
            }
            if is_open {
                div {
                    class: "select-menu-backdrop",
                    onmousedown: move |evt| {
                        evt.prevent_default();
                        open.set(false);
                    },
                }
                div {
                    id: "{list_id}",
                    class: "select-menu-list",
                    role: "listbox",
                    aria_label: aria_label.clone(),
                    onmounted: move |_| {
                        let _ = document::eval(&place_js);
                    },
                    // Keep focus on the trigger so the keyboard keeps working.
                    onmousedown: move |evt| evt.prevent_default(),
                    for (i, o) in options.iter().enumerate() {
                        if o.group.is_some() && (i == 0 || options[i - 1].group != o.group) {
                            div { key: "g-{i}", class: "select-menu-group", role: "presentation",
                                {o.group.clone().unwrap_or_default()}
                            }
                        }
                        {
                            let is_sel = Some(i) == selected;
                            let mut cls = String::from("select-menu-option");
                            if i == active() {
                                cls.push_str(" is-active");
                            }
                            let mut choose = choose.clone();
                            rsx! {
                                div {
                                    key: "o-{i}",
                                    id: "{opt_id(i)}",
                                    class: "{cls}",
                                    role: "option",
                                    aria_selected: "{is_sel}",
                                    title: "{o.label}",
                                    onmouseenter: move |_| active.set(i),
                                    onclick: move |_| choose(i),
                                    span { class: "select-menu-option-label", "{o.label}" }
                                    if is_sel {
                                        super::icons::ActionIcon { name: "check", size: 13, class: "select-menu-check".to_string() }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_steps_and_typeahead() {
        assert_eq!(step(3, 0, -1), 0);
        assert_eq!(step(3, 1, 1), 2);
        assert_eq!(step(3, 2, 8), 2);
        assert_eq!(step(0, 0, 1), 0);

        let opts: Vec<_> = ["Alpha", "beta", "⚡ All", "Bravo"]
            .iter()
            .map(|l| SelectOption::new(*l, *l))
            .collect();
        assert_eq!(typeahead(&opts, 0, 'b'), Some(1));
        assert_eq!(typeahead(&opts, 1, 'B'), Some(3));
        assert_eq!(typeahead(&opts, 3, 'b'), Some(1)); // wraps
        assert_eq!(typeahead(&opts, 0, 'a'), Some(2)); // skips the leading symbol
        assert_eq!(typeahead(&opts, 0, 'z'), None);
    }
}

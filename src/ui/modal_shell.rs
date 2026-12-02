//! Shared modal chrome: title row + ✕ close + strict priority focus lock.

use dioxus::prelude::*;

#[component]
pub fn ModalShell(
    title: String,
    on_close: EventHandler<()>,
    #[props(default)] class: String,
    #[props(default = 2000)] z_index: i32,
    children: Element,
) -> Element {
    let modal_class = if class.is_empty() {
        "modal".to_string()
    } else {
        format!("modal {class}")
    };
    let backdrop_style = format!("z-index: {z_index};");
    let modal_id = use_signal(|| format!("np-modal-{}", uuid::Uuid::new_v4()));

    // Keep keyboard Tab focus locked inside whichever `.modal-backdrop` currently has the highest z-index,
    // and move initial focus into this modal if focus isn't already inside a higher modal.
    use_effect(move || {
        let id = modal_id();
        spawn(async move {
            let script = format!(
                r#"
                (function() {{
                    const getTopmostModal = () => {{
                        const backdrops = Array.from(document.querySelectorAll('.modal-backdrop'));
                        if (!backdrops.length) return null;
                        backdrops.sort((a, b) => {{
                            const za = parseInt(getComputedStyle(a).zIndex || '0', 10) || 0;
                            const zb = parseInt(getComputedStyle(b).zIndex || '0', 10) || 0;
                            return za - zb;
                        }});
                        return backdrops[backdrops.length - 1].querySelector('.modal');
                    }};

                    if (!window.__blitz_modal_focus_trap_installed) {{
                        window.__blitz_modal_focus_trap_installed = true;
                        const focusableSelector = 'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';
                        document.addEventListener('keydown', function(e) {{
                            if (e.key !== 'Tab') return;
                            const topModal = getTopmostModal();
                            if (!topModal) return;
                            const focusables = Array.from(topModal.querySelectorAll(focusableSelector))
                                .filter((el) => el.offsetParent !== null || getComputedStyle(el).position === 'fixed');
                            if (!focusables.length) {{
                                e.preventDefault();
                                topModal.focus();
                                return;
                            }}
                            const first = focusables[0];
                            const last = focusables[focusables.length - 1];
                            const active = document.activeElement;
                            if (!topModal.contains(active)) {{
                                e.preventDefault();
                                (e.shiftKey ? last : first).focus();
                            }} else if (e.shiftKey && (active === first || active === topModal)) {{
                                e.preventDefault();
                                last.focus();
                            }} else if (!e.shiftKey && active === last) {{
                                e.preventDefault();
                                first.focus();
                            }}
                        }}, true);
                    }}

                    setTimeout(() => {{
                        const el = document.getElementById({id_json});
                        const topModal = getTopmostModal();
                        if (!el || topModal !== el) return;
                        const active = document.activeElement;
                        if (active && el.contains(active)) return;
                        const preferred = el.querySelector('[autofocus], input:not([disabled]), textarea:not([disabled]), select:not([disabled])');
                        if (preferred && typeof preferred.focus === 'function') {{
                            preferred.focus();
                        }} else {{
                            el.focus();
                        }}
                    }}, 15);
                }})();
                "#,
                id_json = serde_json::to_string(&id).unwrap_or_else(|_| "\"\"".into())
            );
            let _ = document::eval(&script).await;
        });
    });

    rsx! {
        div {
            class: "modal-backdrop",
            style: "{backdrop_style}",
            onmousedown: move |evt| evt.stop_propagation(),
            onclick: move |_| on_close.call(()),
            oncontextmenu: move |evt| {
                evt.prevent_default();
                evt.stop_propagation();
            },
            div {
                id: "{modal_id()}",
                class: "{modal_class}",
                role: "dialog",
                aria_modal: "true",
                tabindex: "-1",
                onmousedown: move |evt| evt.stop_propagation(),
                onclick: move |evt| evt.stop_propagation(),
                oncontextmenu: move |evt| evt.stop_propagation(),
                div { class: "modal-header",
                    h3 { "{title}" }
                    button {
                        class: "modal-close",
                        r#type: "button",
                        title: "Close",
                        aria_label: "Close",
                        onclick: move |_| on_close.call(()),
                        super::icons::ActionIcon { name: "close", size: 16 }
                    }
                }
                {children}
            }
        }
    }
}

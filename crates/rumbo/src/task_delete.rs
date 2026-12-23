//! Deleting a Jira card, always after asking: Jira keeps no copy of it.

use std::rc::Rc;

use gpui_kit::*;

use rumbo_core::jira::{Deleted, Login};

use crate::jira_account::explain;
use crate::ops::{confirm, notify_info, notify_ok};
use crate::state::{t, ta};

/// What to do once Jira answered, whatever it said (read the cards again).
pub type Done = Rc<dyn Fn(&mut Window, &mut App)>;

/// Asks, then deletes a card.
pub fn ask(
    login: Login,
    key: String,
    title: String,
    done: Done,
    window: &mut Window,
    cx: &mut App,
) {
    confirm(
        window,
        ta(cx, "task-delete-title", [("key", key.clone().into())]),
        ta(cx, "task-delete-body", [("title", title.into())]),
        t(cx, "task-delete-ok"),
        true,
        cx,
        move |window, cx| run(login.clone(), key.clone(), done.clone(), window, cx),
    );
}

/// Deletes a card the person already agreed to delete.
pub fn run(login: Login, key: String, done: Done, window: &mut Window, cx: &mut App) {
    let k = key.clone();
    let task = cx
        .background_executor()
        .spawn(async move { login.delete_card(&k) });
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            cx.update(|window, cx| {
                let args = [("key", key.into())];
                match result {
                    Ok(Deleted::Done) => notify_ok(window, ta(cx, "task-deleted", args), cx),
                    Ok(Deleted::Missing) => {
                        notify_info(window, ta(cx, "task-delete-missing", args), cx)
                    }
                    Ok(Deleted::NotAllowed) => {
                        notify_info(window, ta(cx, "task-delete-not-allowed", args), cx)
                    }
                    Err(e) => notify_info(window, explain(&e, cx), cx),
                }
                done(window, cx);
            })
            .ok();
        })
        .detach();
}

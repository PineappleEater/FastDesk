use std::sync::Mutex;

use fastdesk_proto::RemoteDisplayInfo;

pub(super) fn shortcut_target(displays: &[RemoteDisplayInfo], index: usize) -> Option<String> {
    let mut enabled = displays.iter().filter(|d| d.enabled);
    enabled.clone().nth(1)?;
    let id = &enabled.nth(index)?.id;
    (!id.is_empty()).then(|| id.clone())
}

pub(super) struct PendingDisplayRequest<'a, T>(&'a Mutex<Option<T>>);

impl<'a, T> PendingDisplayRequest<'a, T> {
    pub(super) fn reserve(slot: &'a Mutex<Option<T>>, reply: T) -> Result<Self, String> {
        let mut pending = slot.lock().map_err(|err| err.to_string())?;
        if pending.is_some() {
            return Err("远端显示请求尚未完成".into());
        }
        *pending = Some(reply);
        Ok(Self(slot))
    }
}

impl<T> Drop for PendingDisplayRequest<'_, T> {
    fn drop(&mut self) {
        if let Ok(mut pending) = self.0.lock() {
            *pending = None;
        }
    }
}

pub(super) fn confirm_display_switch<T>(
    requested: &str,
    reply: Option<T>,
    active_id: impl FnOnce(&T) -> &str,
) -> Result<T, &'static str> {
    let reply = reply.ok_or("远端响应显示器切换超时")?;
    if active_id(&reply) != requested {
        return Err("远端未确认切换到指定显示器");
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_numbers_match_the_enabled_display_order() {
        let mut list: Vec<_> = (1..=6)
            .map(|n| RemoteDisplayInfo {
                id: format!("panel-{n}"),
                enabled: n != 2,
                ..Default::default()
            })
            .collect();
        assert_eq!(shortcut_target(&list, 4).as_deref(), Some("panel-6"));
        assert_eq!(shortcut_target(&list, 5), None);
        assert_eq!(shortcut_target(&list[..2], 0), None);
        list.reverse();
        assert_eq!(shortcut_target(&list, 4).as_deref(), Some("panel-1"));
        list[0].id.clear();
        assert_eq!(shortcut_target(&list, 0), None);
    }

    #[test]
    fn pending_display_request_preserves_the_existing_waiter() {
        let slot = Mutex::new(None);
        let request = PendingDisplayRequest::reserve(&slot, "first").unwrap();
        assert!(PendingDisplayRequest::reserve(&slot, "second").is_err());
        assert_eq!(*slot.lock().unwrap(), Some("first"));
        drop(request);
        assert_eq!(*slot.lock().unwrap(), None);
    }

    #[test]
    fn pending_display_request_releases_the_slot_on_send_failure() {
        fn send_failure(slot: &Mutex<Option<&'static str>>) -> Result<(), String> {
            let _request = PendingDisplayRequest::reserve(slot, "failed send")?;
            Err("send failed".into())
        }

        let slot = Mutex::new(None);
        assert!(send_failure(&slot).is_err());
        assert_eq!(*slot.lock().unwrap(), None);
        assert!(PendingDisplayRequest::reserve(&slot, "retry").is_ok());
    }

    #[test]
    fn pending_display_request_can_release_an_acknowledged_slot() {
        let slot = Mutex::new(None);
        let request = PendingDisplayRequest::reserve(&slot, "requested").unwrap();
        assert_eq!(slot.lock().unwrap().take(), Some("requested"));
        drop(request);
        assert!(PendingDisplayRequest::reserve(&slot, "next").is_ok());
    }

    #[test]
    fn switch_requires_confirmation_of_the_requested_display() {
        let matching = ("display5", 1920);
        assert_eq!(
            confirm_display_switch("display5", Some(matching), |reply| reply.0),
            Ok(matching)
        );
        assert!(confirm_display_switch("display5", Some("display4"), |id| id).is_err());
        assert!(confirm_display_switch("display5", Some(""), |id| id).is_err());
    }

    #[test]
    fn switch_times_out_without_a_confirmation() {
        assert!(confirm_display_switch("display5", None::<&str>, |id| id).is_err());
    }
}

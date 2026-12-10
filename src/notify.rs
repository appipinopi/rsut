use crate::util::home_dir;
use std::fs;

#[derive(Clone, Debug)]
pub struct Notification {
    pub title: String,
    pub body: String,
    pub level: String,
}

pub fn send(notification: &Notification) {
    if cfg!(windows) {
        let script = format!(
            "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; $template = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); $textNodes = $template.GetElementsByTagName('text'); $textNodes[0].AppendChild($template.CreateTextNode('{}')) | Out-Null; $textNodes[1].AppendChild($template.CreateTextNode('{}')) | Out-Null; $toast = [Windows.UI.Notifications.ToastNotification]::new($template); [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('rsut').Show($toast)",
            notification.title.replace('\'', ""),
            notification.body.replace('\'', "")
        );
        let _ = crate::util::run_shell(&script, None);
    } else if cfg!(target_os = "macos") {
        let script = format!("display notification \"{}\" with title \"{}\"", notification.body, notification.title);
        let _ = crate::util::run("osascript", &["-e", &script], None);
    } else {
        if crate::util::which("notify-send") {
            let _ = crate::util::run("notify-send", &[&notification.title, &notification.body], None);
        } else {
            let log = home_dir().join(".rsut").join("notifications.log");
            let _ = fs::create_dir_all(log.parent().unwrap());
            if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&log) {
                use std::io::Write;
                let _ = writeln!(file, "[{}] {} - {}", crate::util::now_secs(), notification.title, notification.body);
            }
        }
    }
}

pub fn log_notification(notification: &Notification) {
    let log = home_dir().join(".rsut").join("notifications.log");
    let _ = fs::create_dir_all(log.parent().unwrap());
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&log) {
        use std::io::Write;
        let _ = writeln!(file, "[{}] [{}] {} - {}", crate::util::now_secs(), notification.level, notification.title, notification.body);
    }
}

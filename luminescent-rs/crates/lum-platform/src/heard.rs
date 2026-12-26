//! Desktop notifications of other programs, heard as they are sent (for the automations). Nothing is kept here.

/// One notification: the program, its title and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub app: String,
    pub title: String,
    pub text: String,
}

/// Listens for as long as `on` says so (looked at with every one that comes) and tells `sink`. On a thread of its own.
#[cfg(target_os = "linux")]
pub fn listen(on: impl Fn() -> bool + Send + 'static, sink: impl Fn(Heard) + Send + 'static) {
    let spawned = std::thread::Builder::new().name("lum-heard".into()).spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => return tracing::warn!("can not hear notifications: {e}"),
        };
        if let Err(e) = runtime.block_on(monitor(on, sink)) {
            tracing::warn!("can not hear notifications: {e}");
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("can not hear notifications: {e}");
    }
}

#[cfg(not(target_os = "linux"))]
pub fn listen(_on: impl Fn() -> bool + Send + 'static, _sink: impl Fn(Heard) + Send + 'static) {}

#[cfg(target_os = "linux")]
async fn monitor(on: impl Fn() -> bool, sink: impl Fn(Heard)) -> zbus::Result<()> {
    use zbus::export::futures_core::Stream;
    // a connection that only listens: the bus sends it copies of the calls, and it can not say anything itself
    let bus = zbus::Connection::session().await?;
    let mut messages = zbus::MessageStream::from(&bus);
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::MethodCall)
        .interface("org.freedesktop.Notifications")?
        .member("Notify")?
        .build();
    zbus::fdo::MonitoringProxy::new(&bus).await?.become_monitor(&[rule], 0).await?;
    while let Some(message) = std::future::poll_fn(|cx| std::pin::Pin::new(&mut messages).poll_next(cx)).await
    {
        if !on() {
            break;
        }
        if let Ok(message) = message
            && let Some(heard) = read(&message)
        {
            sink(heard);
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn read(message: &zbus::Message) -> Option<Heard> {
    if message.header().member()?.as_str() != "Notify" {
        return None;
    }
    type Body = (
        String,
        u32,
        String,
        String,
        String,
        Vec<String>,
        std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
        i32,
    );
    let (app, _, _, title, text, ..) = message.body().deserialize::<Body>().ok()?;
    // our own would set off the flow that sent them
    (app != lum_core::APP_NAME).then_some(Heard { app, title, text })
}

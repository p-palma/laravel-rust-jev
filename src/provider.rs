use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::client::Jev;
use crate::config::JevConfig;

/// Reads the `jev` configuration section, registers the [`Jev`] client and the `jev:check` command.
///
/// Register in `src/app.rs`:
///
/// ```no_run
/// use laravel::Application;
/// use laravel_rust_jev::JevServiceProvider;
///
/// Application::configure().with_providers(|providers| {
///     providers.add(JevServiceProvider);
/// });
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct JevServiceProvider;

impl ServiceProvider for JevServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        let jev = Jev::from_config(app.config().section::<JevConfig>());
        app.instance(jev);
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}

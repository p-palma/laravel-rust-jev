use laravel::console::{Console, command};
use laravel::container::Inject;

use crate::client::Jev;

const EXIT_SUCCESS: u8 = 0;
const EXIT_FAILURE: u8 = 1;

/// Check the TypeSafe API key and list the models it may use, without asking Jev anything.
#[command("jev:check")]
pub async fn check(console: &mut Console, jev: Inject<Jev>) -> u8 {
    let models = match jev.models().await {
        Ok(models) => models,
        Err(error) => {
            console.error(error.to_string());
            return EXIT_FAILURE;
        }
    };

    console.table(
        ["Model", "Released", "Description"],
        models
            .iter()
            .map(|model| [model.name(), model.release_date(), model.description()]),
    );

    let default_model = jev.default_model();
    if models.iter().any(|model| model.name() == default_model) {
        console.success(format!(
            "TypeSafe accepted the key, and the default model `{default_model}` is available."
        ));
        EXIT_SUCCESS
    } else {
        console.error(format!(
            "TypeSafe accepted the key, but the default model `{default_model}` isn't listed. Check TYPESAFE_DEFAULT_MODEL."
        ));
        EXIT_FAILURE
    }
}

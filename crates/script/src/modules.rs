//! Modules importing others, with `import` statements and `import()`:
//! each module's code is fetched when it is first imported, with the
//! sender the browser gives (see [`Scripts::set_module_sender`]), and kept
//! by the engine after that. The script waits while it is fetched, and the
//! time that takes doesn't count against its time limit.
//! See <https://html.spec.whatwg.org/multipage/webappapis.html#fetch-a-single-module-script>

use std::sync::{Arc, Mutex};
use std::time::Instant;

use net::{Credentials, Destination, Mode, Redirect, Request};
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{Ctx, Error, Exception, Module};
use url::Url;

use crate::dom::Shared;
use crate::lock;

/// Sends a request for a module's code at once, and gives the answer, or
/// why there is none.
pub type ModuleSender = Arc<dyn Fn(&Request) -> Result<net::Response, String> + Send + Sync>;

/// The most modules a page may load: more is a page that never stops.
const MAX_MODULES: usize = 500;

/// Turns what an `import` names into the full URL of a module.
pub(crate) struct ModuleResolver {
    pub(crate) shared: Arc<Shared>,
}

impl Resolver for ModuleResolver {
    /// `name` against `base`, the URL of the module or script importing
    /// it (or the page's base URL, if that isn't one). It must be a full
    /// URL or start with `/`, `./` or `../`: a bare name such as `lit`
    /// needs an import map, which Termantula doesn't have.
    /// See <https://html.spec.whatwg.org/multipage/webappapis.html#resolve-a-module-specifier>
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        let page_base = lock(&self.shared.urls)
            .as_ref()
            .map(|urls| urls.base.clone());
        let base = Url::parse(base).ok().or(page_base);
        let relative = name.starts_with('/') || name.starts_with("./") || name.starts_with("../");
        let url = if relative {
            base.and_then(|base| base.join(name).ok())
        } else {
            Url::parse(name).ok()
        };
        match url {
            Some(url) => Ok(url.to_string()),
            None => Err(Error::new_resolving_message(
                "",
                name,
                "a module is named by a URL, or a path starting with '/', './' or '../'",
            )),
        }
    }
}

/// Fetches a module's code and declares it.
pub(crate) struct ModuleLoader {
    pub(crate) shared: Arc<Shared>,
    /// When the script running must stop, put off by the time a fetch
    /// takes.
    pub(crate) deadline: Arc<Mutex<Instant>>,
    /// How many modules have been fetched.
    pub(crate) loaded: usize,
}

impl Loader for ModuleLoader {
    /// The module at `name`, a full URL, fetched as a module is: from
    /// another origin only if its server allows it (CORS), without the
    /// user's cookies there.
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        // A TypeError, as browsers reject a failed `import()` with.
        let fail = |why: &str| {
            Exception::throw_type(ctx, &format!("could not load module '{name}': {why}"))
        };
        let sender = lock(&self.shared.module_sender).clone();
        let Some(sender) = sender else {
            return Err(fail("modules can't be loaded here"));
        };
        let page = lock(&self.shared.urls)
            .as_ref()
            .map(|urls| urls.page.clone());
        let (Some(page), Ok(url)) = (page, Url::parse(name)) else {
            return Err(fail("not a URL"));
        };
        if self.loaded >= MAX_MODULES {
            return Err(fail("too many modules"));
        }
        self.loaded += 1;
        let request = Request {
            method: "GET".to_string(),
            url,
            headers: Vec::new(),
            body: None,
            page,
            mode: Mode::Cors,
            credentials: Credentials::SameOrigin,
            redirect: Redirect::Follow,
            destination: Destination::Script,
        };
        let started = Instant::now();
        let answer = sender(&request);
        *lock(&self.deadline) += started.elapsed();
        let response = answer.map_err(|why| fail(&why))?;
        if !(200..300).contains(&response.status) {
            return Err(fail(&format!("the server answered {}", response.status)));
        }
        let source = String::from_utf8_lossy(&response.body).into_owned();
        let module = Module::declare(ctx.clone(), name, source)?;
        set_meta_url(&module, name)?;
        Ok(module)
    }
}

/// Sets `import.meta.url` in `module` to `url`, where it is from.
/// See <https://html.spec.whatwg.org/multipage/webappapis.html#hostgetimportmetaproperties>
pub(crate) fn set_meta_url(module: &Module<'_, Declared>, url: &str) -> rquickjs::Result<()> {
    module.meta()?.set("url", url)
}

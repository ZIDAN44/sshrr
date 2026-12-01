//! Reaching the user's SSH agent on each platform.

use russh::keys::agent::client::{AgentClient, AgentStream};

pub(crate) type Agent = AgentClient<Box<dyn AgentStream + Send + Unpin + 'static>>;

/// Connect to the running agent: `SSH_AUTH_SOCK` on Unix; on Windows the OpenSSH agent's
/// named pipe (or `SSH_AUTH_SOCK` if it names a pipe), then Pageant.
pub(crate) async fn connect() -> Result<Agent, String> {
    #[cfg(unix)]
    {
        AgentClient::connect_env().await.map(AgentClient::dynamic).map_err(|e| format!("no SSH agent found (is SSH_AUTH_SOCK set?): {e}"))
    }
    #[cfg(windows)]
    {
        let pipe =
            std::env::var("SSH_AUTH_SOCK").ok().filter(|p| p.starts_with(r"\\.\pipe\")).unwrap_or_else(|| r"\\.\pipe\openssh-ssh-agent".to_owned());
        match AgentClient::connect_named_pipe(&pipe).await {
            Ok(agent) => Ok(agent.dynamic()),
            Err(pipe_err) => match AgentClient::connect_pageant().await {
                Ok(agent) => Ok(agent.dynamic()),
                Err(pageant_err) => Err(format!(
                    "no SSH agent found (OpenSSH agent at {pipe}: {pipe_err}; Pageant: {pageant_err}). \
                     Start the \"OpenSSH Authentication Agent\" service or Pageant."
                )),
            },
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err("SSH agents are not supported on this platform".to_owned())
    }
}

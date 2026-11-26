import React from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import "./styles.css";

type SidecarState = {
  status: "stopped" | "starting" | "running" | "error";
  executable_path: string | null;
  port: number | null;
  base_url: string | null;
  token_configured: boolean;
  last_error: string | null;
};

async function loadSidecarStatus(): Promise<SidecarState> {
  return invoke("sidecar_status");
}

function App() {
  const [state, setState] = React.useState<SidecarState | null>(null);
  const [message, setMessage] = React.useState<string | null>(null);

  React.useEffect(() => {
    loadSidecarStatus().then(setState).catch((error: unknown) => {
      setState(null);
      setMessage(String(error));
    });
  }, []);

  const request = async (command: "sidecar_start" | "sidecar_stop") => {
    setMessage(`${command} is a placeholder in F01.`);
    try {
      await invoke(command);
      setState(await loadSidecarStatus());
    } catch (error: unknown) {
      setMessage(String(error));
    }
  };

  return (
    <main>
      <h1>Hive Desktop</h1>
      <p>Tauri shell placeholder — business views and backend integration land in F02/F03.</p>
      <dl>
        <dt>Status</dt>
        <dd>{state?.status ?? "unknown"}</dd>
        <dt>Executable</dt>
        <dd>{state?.executable_path ?? "not configured"}</dd>
        <dt>Base URL</dt>
        <dd>{state?.base_url ?? "not resolved"}</dd>
        <dt>Token</dt>
        <dd>{state?.token_configured ? "configured" : "not configured"}</dd>
      </dl>
      <button type="button" onClick={() => void request("sidecar_start")}>
        Start sidecar
      </button>
      <button type="button" onClick={() => void request("sidecar_stop")}>
        Stop sidecar
      </button>
      {message ? <p role="status">{message}</p> : null}
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<App />);

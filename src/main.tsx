import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import ChatSurface from "./ChatSurface";
import LandingPage from "./LandingPage";
import PlatformSurface from "./PlatformSurface";
import "./styles.css";
import "./landing.css";

const requestedSurface = new URLSearchParams(window.location.search).get("surface");
const surface = requestedSurface ?? ("__TAURI_INTERNALS__" in window ? "pet" : "site");
document.documentElement.dataset.surface = surface === "chat" ? "chat" : surface === "platform" ? "platform" : surface === "site" ? "site" : "pet";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {surface === "chat" ? <ChatSurface /> : surface === "platform" ? <PlatformSurface /> : surface === "site" ? <LandingPage /> : <App />}
  </React.StrictMode>,
);

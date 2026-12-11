import { getCurrentWindow } from "@tauri-apps/api/window";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { Island } from "./island/Island";
import { SettingsApp } from "./SettingsApp";
import "./styles.css";

/** Which screen a window shows, by its label. */
export function windowKind(label: string): "settings" | "island" {
  return label === "settings" ? "settings" : "island";
}

const kind = windowKind(getCurrentWindow().label);
if (kind === "island") document.documentElement.classList.add("island");

createRoot(document.getElementById("root")!).render(
  <StrictMode>{kind === "settings" ? <SettingsApp /> : <Island />}</StrictMode>,
);

import { getCurrentWindow } from "@tauri-apps/api/window";
import { mount } from "svelte";
import App from "./App.svelte";
import Player from "./Player.svelte";
import "@fontsource-variable/inter";
import "@fontsource-variable/outfit";
import "./app.css";

const isPlayer = getCurrentWindow().label === "player";
// The player page is transparent so that the video shows through it.
document.documentElement.classList.toggle("player", isPlayer);
mount(isPlayer ? Player : App, { target: document.body });

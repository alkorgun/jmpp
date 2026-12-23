import { mount } from "svelte";
import App from "./App.svelte";
import "./app.css";
import { applyTheme } from "./lib/theme";

applyTheme();
mount(App, { target: document.body });

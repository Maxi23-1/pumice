import "@fontsource-variable/onest/wght.css";
import "./styles/base.css";
import "./styles/kit.css";
import "./styles/shell.css";
import { render } from "solid-js/web";
import { App } from "./shell/App";

render(() => <App />, document.getElementById("root")!);

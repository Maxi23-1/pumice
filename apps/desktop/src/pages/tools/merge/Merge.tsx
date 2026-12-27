import { Show } from "solid-js";
import { segments } from "../../../lib/router";
import { Editor } from "./Editor";
import { Start } from "./Start";
import "./merge.css";

export default function Merge() {
  return (
    <Show when={segments()[2]} fallback={<Start />} keyed>
      {(id) => <Editor id={id} />}
    </Show>
  );
}

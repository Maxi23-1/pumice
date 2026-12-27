// Making and editing texture packs.
import { lazy, Show } from "solid-js";
import { query, segments } from "../../../lib/router";
import { Home } from "./Home";
import "../merge/merge.css";
import "./textures.css";

const Pack = lazy(() => import("./Pack"));
const Paint = lazy(() => import("./Paint"));

export default function Textures() {
  const key = () => segments()[2] && `${segments()[2]}\n${query().get("edit") ?? ""}`;
  return (
    <Show when={key()} fallback={<Home />} keyed>
      {(k) => {
        const [id, path] = k.split("\n") as [string, string];
        return path ? <Paint id={id} path={path} /> : <Pack id={id} />;
      }}
    </Show>
  );
}

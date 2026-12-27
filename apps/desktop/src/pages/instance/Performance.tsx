// How the instance runs, and a lab to find out what makes it run better.
import { createMemo, Match, Switch } from "solid-js";
import { segments } from "../../lib/router";
import { useInst } from "./data";
import { Lab } from "./performance/Lab";
import { NewTest } from "./performance/NewTest";
import { Result } from "./performance/Result";
import { Runs } from "./performance/Runs";
import { Startup } from "./performance/Startup";
import "./performance/performance.css";

export default function Performance() {
  const d = useInst();
  const lab = createMemo(() => (segments()[3] === "lab" ? segments()[4] : undefined));
  return (
    <Switch
      fallback={
        <div class="pf">
          <Runs />
          <Startup />
          <Lab />
        </div>
      }
    >
      <Match when={lab() === "new"}>
        <NewTest />
      </Match>
      <Match when={lab()} keyed>
        {(id) => <Result id={id} back={d.at("performance")} />}
      </Match>
    </Switch>
  );
}

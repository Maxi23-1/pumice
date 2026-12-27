// A small file on any web space that friends keep following, and the way to follow somebody.
import { createSignal, Show } from "solid-js";
import { call } from "../../../api/client";
import type { Published } from "../../../api/types";
import { saveFile } from "../../../lib/files";
import { bytes, t } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { Button, Callout, Icon, TextField, toast } from "../../../ui/kit";
import { useInst } from "../data";
import { LeftOutList, type What, WhatList } from "./What";

export function Follow(props: { what: What }) {
  const d = useInst();
  const [version, setVersion] = createSignal("");
  const [url, setUrl] = createSignal("");
  const [done, setDone] = createSignal<Published>();
  const good = () => /^https:\/\/[^\s/]+\.[^\s/]+\/\S+/.test(url().trim());
  const publish = async () => {
    const path = await saveFile({ title: t("share.saveTitle"), name: `${d.inst().name.replace(/[\\/:*?"<>|]/g, "")}.json`, extension: "json" });
    if (!path) return;
    setDone(await call("share.publish", { instance: d.id, path, version: version().trim() || null, include: props.what.include() }));
    toast({ tone: "ok", title: t("share.saved"), body: path.split(/[\\/]/).pop() });
  };
  return (
    <>
      <div class="sh-two">
        <WhatList what={props.what} mods={t("share.modsFollow")} />
        <aside class="card sh-out">
          <h3>{t("share.followTitle")}</h3>
          <ol class="sh-steps">
            <li>
              <b>{t("share.step1")}</b>
              <span class="soft">{t("share.step1Body")}</span>
              <TextField value={version()} onInput={setVersion} maxlength={40} placeholder={t("share.versionHint")} aria-label={t("share.version")} />
              <Button tone="primary" icon="download" onClick={publish}>
                {t("share.saveList")}
              </Button>
            </li>
            <li>
              <b>{t("share.step2")}</b>
              <span class="soft">{t("share.step2Body")}</span>
            </li>
            <li>
              <b>{t("share.step3")}</b>
              <span class="soft">{t("share.step3Body")}</span>
            </li>
          </ol>
          <Show when={done()}>
            {(p) => (
              <>
                <Callout tone="ok" title={t("share.savedAs", { name: p().path.split(/[\\/]/).pop()!, size: bytes(p().size) })}>
                  {t("share.publishedBody")}
                </Callout>
                <LeftOutList items={p().notIncluded} />
              </>
            )}
          </Show>
          <p class="sh-note">
            <Icon name="refresh-cw" size={17} /> {t("share.again")}
          </p>
          <p class="sh-note">
            <Icon name="eye" size={17} /> {t("share.public")}
          </p>
        </aside>
      </div>
      <form
        class="card sh-other"
        onSubmit={(e) => {
          e.preventDefault();
          if (good()) navigate(`/tools/import?url=${encodeURIComponent(url().trim())}`);
        }}
      >
        <Icon name="user-plus" size={22} />
        <div class="grow">
          <h3>{t("share.followOther")}</h3>
          <p class="soft">{t("share.followOtherBody")}</p>
          <div class="row">
            <TextField fieldClass="grow" type="url" icon="link" value={url()} onInput={setUrl} invalid={!!url().trim() && !good()} placeholder="https://" aria-label={t("share.address")} />
            <Button type="submit" disabled={!good()}>
              {t("share.look")}
            </Button>
          </div>
          <Show when={url().trim() && !good()}>
            <span class="hint" data-tone="danger">
              {t("share.badAddress")}
            </span>
          </Show>
        </div>
      </form>
    </>
  );
}

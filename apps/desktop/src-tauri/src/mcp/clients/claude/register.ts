import type { Register } from "claude-code";

const channel = __AGENT_HUD_CHANNEL__;
const sessionName = /^[a-zA-Z0-9_-]{1,180}$/;
const claimMs = 60_000;

export const register: Register = (on) => {
  // The main loop is busy while its own turn runs. Sub-agent turns do not count.
  // A reload starts idle, and a Claude Code without these events delivers at once.
  let busy = false;
  try {
    on("turn.start", async (_$, event, next) => {
      if (event.agentId === undefined) busy = true;
      return next(event);
    });
    on("turn.complete", async (_$, event, next) => {
      if (event.agentId === undefined) busy = false;
      return next(event);
    });
  } catch {
    // Messages go in immediately when the client has no turn events.
  }

  on("session.start", async ($, event, next) => {
    const result = await next(event);
    let polling = false;
    let lastId = "";
    let checkInAt = 0;
    $.clock.every(1_000, () => {
      if (polling) return;
      polling = true;
      void (async () => {
        try {
          const id = await $.session.id();
          if (!sessionName.test(id)) return;
          const now = await $.clock.now();
          if (id !== lastId || now - checkInAt >= 5_000) {
            if (lastId && id !== lastId) {
              await $.fs.write(channel + "/sessions/" + lastId + ".json", JSON.stringify({ ended: now }));
            }
            await $.fs.write(channel + "/sessions/" + id + ".json", JSON.stringify({ at: now, channelVersion: 2 }));
            lastId = id;
            checkInAt = now;
          }
          const folder = channel + "/prompts/" + id;
          if (!await $.fs.exists(folder)) return;
          const entries = await $.fs.list(folder);
          const pending: { path: string; cancel: string; at: number; expiresAt: number; text: string; asUser: boolean }[] = [];
          for (const entry of entries) {
            if (entry.kind !== "file" || !/^m-[a-zA-Z0-9_-]+\.json$/.test(entry.name)) continue;
            const path = folder + "/" + entry.name;
            try {
              const prompt = JSON.parse(await $.fs.read(path));
              const stamp = Number(prompt.takenAt || prompt.cancelledAt || prompt.startedAt || prompt.expiredAt || 0);
              if (stamp && now - stamp >= claimMs) {
                const remove = ($ as { fs: { remove?: (path: string) => Promise<void> } }).fs.remove;
                if (remove) await remove(path).catch(() => {});
                continue;
              }
              if (typeof prompt.text !== "string" || prompt.takenAt !== undefined || prompt.cancelledAt !== undefined || prompt.expiredAt !== undefined) continue;
              pending.push({
                path,
                cancel: path.slice(0, -5) + ".cancel",
                at: Number(prompt.at) || 0,
                expiresAt: Number(prompt.expiresAt),
                text: prompt.text,
                asUser: prompt.asUser === true,
              });
            } catch {}
          }
          pending.sort((a, b) => a.at - b.at);
          for (const prompt of pending) {
            const takenAt = await $.clock.now();
            if (await $.fs.exists(prompt.cancel)) {
              await $.fs.write(prompt.path, JSON.stringify({ cancelledAt: takenAt }));
              continue;
            }
            if (prompt.expiresAt <= takenAt) {
              await $.fs.write(prompt.path, JSON.stringify({ expiredAt: takenAt }));
              continue;
            }
            // Still waiting on the main loop: leave it unclaimed so it can be withdrawn.
            if (busy) continue;
            await $.fs.write(prompt.path, JSON.stringify({ takenAt }));
            if (await $.fs.exists(prompt.cancel)) {
              await $.fs.write(prompt.path, JSON.stringify({ takenAt, cancelledAt: await $.clock.now() }));
              continue;
            }
            busy = true;
            const submission = prompt.asUser
              ? $.prompt.submit({ text: prompt.text, asUser: true })
              : $.prompt.submit({ text: prompt.text });
            void submission.then(
              async (response) => {
                const dropped = (response as { drop?: unknown }).drop;
                if (dropped !== undefined) busy = false;
                const receipt = dropped === undefined ? { startedAt: await $.clock.now() } : { refused: String(dropped) };
                await $.fs.write(prompt.path, JSON.stringify({ takenAt, ...receipt }));
              },
              async (error) => {
                busy = false;
                await $.fs.write(prompt.path, JSON.stringify({ takenAt, refused: String(error) }));
              },
            ).catch(() => { busy = false; });
            // One message per idle moment. The next waits until this turn ends.
            break;
          }
        } catch {
          // The check-in expires if the client stops accepting a mailbox poll.
        } finally {
          polling = false;
        }
      })();
    });
    return result;
  });

  on("session.end", async ($, event, next) => {
    if (sessionName.test(event.sessionId)) {
      try {
        await $.fs.write(channel + "/sessions/" + event.sessionId + ".json", JSON.stringify({ ended: await $.clock.now() }));
      } catch {}
    }
    return next(event);
  });
};

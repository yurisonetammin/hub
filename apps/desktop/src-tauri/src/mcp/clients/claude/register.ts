import type { Register } from "claude-code";

const channel = __AGENT_HUD_CHANNEL__;
const sessionName = /^[a-zA-Z0-9_-]{1,180}$/;

export const register: Register = (on) => {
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
            await $.fs.write(channel + "/sessions/" + id + ".json", JSON.stringify({ at: now, channelVersion: 1 }));
            lastId = id;
            checkInAt = now;
          }
          const folder = channel + "/prompts/" + id;
          if (!await $.fs.exists(folder)) return;
          const pending: { path: string; at: number; expiresAt: number; text: string; asUser: boolean }[] = [];
          for (const entry of await $.fs.list(folder)) {
            if (entry.kind !== "file" || !/^m-[a-f0-9]+\.json$/.test(entry.name)) continue;
            const path = folder + "/" + entry.name;
            try {
              const prompt = JSON.parse(await $.fs.read(path));
              if (typeof prompt.text !== "string" || typeof prompt.expiresAt !== "number") continue;
              pending.push({ path, at: Number(prompt.at), expiresAt: prompt.expiresAt, text: prompt.text, asUser: prompt.asUser === true });
            } catch {}
          }
          pending.sort((a, b) => a.at - b.at);
          for (const prompt of pending) {
            const takenAt = await $.clock.now();
            if (prompt.expiresAt <= takenAt) {
              await $.fs.write(prompt.path, JSON.stringify({ expiredAt: takenAt }));
              continue;
            }
            await $.fs.write(prompt.path, JSON.stringify({ takenAt }));
            const submission = prompt.asUser
              ? $.prompt.submit({ text: prompt.text, asUser: true })
              : $.prompt.submit({ text: prompt.text });
            void submission.then(
              async (response) => {
                const dropped = (response as { drop?: unknown }).drop;
                const receipt = dropped === undefined ? { startedAt: await $.clock.now() } : { refused: String(dropped) };
                await $.fs.write(prompt.path, JSON.stringify({ takenAt, ...receipt }));
              },
              async () => $.fs.write(prompt.path, JSON.stringify({ takenAt, refused: "Submission was refused." })),
            ).catch(() => {});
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

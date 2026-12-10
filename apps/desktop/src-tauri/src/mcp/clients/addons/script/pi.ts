export default function (pi) {
  let context;
  let stop;
  let activeId;
  let lastCheckIn = 0;
  function present(ctx) {
    const id = ctx.sessionManager.getSessionId();
    if (activeId && activeId !== id) stopCheckIn(activeId);
    activeId = id;
    checkIn(id, {
      status: ctx.isIdle() ? "idle" : "running",
      cwd: ctx.cwd,
      title: ctx.sessionManager.getSessionName?.() || "Pi",
    });
    lastCheckIn = Date.now();
  }
  const poll = async () => {
    if (!context) return;
    if (Date.now() - lastCheckIn > 5_000) present(context);
    if (!context.isIdle()) return;
    const prompt = mailbox(context.sessionManager.getSessionId());
    if (!prompt) return;
    try {
      await pi.sendUserMessage(prompt.text);
      prompt.report({ startedAt: Date.now() });
    } catch {
      prompt.report({ refused: "Pi rejected the prompt." });
    }
  };
  pi.on("session_start", (_event, ctx) => {
    context = ctx;
    present(ctx);
    if (!stop) stop = repeat(poll, 2_000);
    if (validId(activeId)) prune(mailPath("prompts", activeId));
  });
  pi.on("agent_start", (_event, ctx) => present(ctx));
  pi.on("agent_settled", (_event, ctx) => present(ctx));
  pi.on("agent_end", (_event, ctx) => present(ctx));
  pi.on("tool_execution_start", (event, ctx) => {
    noteCall(ctx.sessionManager.getSessionId(), event.toolName, event.args, event.toolCallId);
  });
  pi.on("tool_execution_end", (event) => clearCall(event.toolCallId));
  pi.on("session_shutdown", () => {
    stop?.();
    stop = context = undefined;
    stopCheckIn(activeId);
  });
}

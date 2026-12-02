import {
  ButtonStyle,
  ComponentType,
  MessageFlags,
  PermissionFlagsBits,
  type APIMessageTopLevelComponent,
  type ButtonInteraction,
} from "discord.js";
import { COLORS, type CommunityConfig } from "./config.js";
import type { MissingDetail, SimilarIssue } from "./forum.js";
import { getIssue } from "./github.js";
import { closeAsDuplicate, forumThread, markTracked, tagIds } from "./triage.js";

const PREFIX = "dup:";

type Component = Record<string, unknown>;

export type Confirmation =
  | { kind: "post"; id: string }
  | { kind: "issue"; number: number }
  | { kind: "all"; ids: string[]; issue?: number }
  | { kind: "no" };

const MISSING_LINES: Record<MissingDetail, string> = {
  platform: "🖥️ **Platform**: add its tag to your post",
  version: "🏷️ **Ardia version**: Settings → About",
  steps: "🪜 **Steps**: what you did, expected, got",
};

const text = (content: string): Component => ({ type: ComponentType.TextDisplay, content });
const button = (label: string, customId: string, style = ButtonStyle.Secondary, emoji?: string): Component => ({
  type: ComponentType.Button,
  style,
  label,
  custom_id: customId,
  ...(emoji ? { emoji: { name: emoji } } : {}),
});
const section = (content: string, accessory: Component): Component => ({ type: ComponentType.Section, components: [text(content)], accessory });
const short = (title: string, max = 60) => (title.length > max ? `${title.slice(0, max - 1)}…` : title);

const MISSING_TITLE = "### 📝 Help us fix it faster";
const COMPLETE_TITLE = "### ✅ All set, thanks!";

export function missingBlock(missing: MissingDetail[]): string {
  return missing.length
    ? `${MISSING_TITLE}\n${missing.map((detail) => MISSING_LINES[detail]).join("\n")}\n-# Edit your post or just reply here.`
    : `${COMPLETE_TITLE}\n-# The team has what it needs to look into it.`;
}

export function updateMissingBlock(components: unknown[], missing: MissingDetail[]): APIMessageTopLevelComponent[] | undefined {
  let changed = false;
  const next = (components as Component[]).map((component) => {
    if (component.type !== ComponentType.Container) return component;
    const inner = ((component.components as Component[]) ?? []).map((item) => {
      const content = String(item.content ?? "");
      if (item.type !== ComponentType.TextDisplay || !(content.startsWith(MISSING_TITLE) || content.startsWith(COMPLETE_TITLE))) return item;
      const updated = missingBlock(missing);
      if (updated === content) return item;
      changed = true;
      return { ...item, content: updated };
    });
    return { ...component, components: inner };
  });
  return changed ? next as unknown as APIMessageTopLevelComponent[] : undefined;
}

export function triageCard(input: {
  kind: "bug" | "idea";
  missing: MissingDetail[];
  posts: { id: string; title: string }[];
  issues: SimilarIssue[];
  existing?: string;
}): APIMessageTopLevelComponent[] | undefined {
  const posts = input.posts.slice(0, 3);
  const issues = input.issues.slice(0, 1);
  const hasMatches = posts.length + issues.length > 0;
  if (!input.missing.length && !hasMatches && !input.existing) return undefined;

  const components: Component[] = [];
  if (input.existing) {
    components.push(text(`### ✨ Good news: Ardia can already do this\n${input.existing}\n-# Not quite what you meant? Keep the post open, the team will have a look.`));
    if (input.missing.length || hasMatches) components.push({ type: ComponentType.Separator, divider: true, spacing: 1 });
  }
  if (input.missing.length) components.push(text(missingBlock(input.missing)));
  if (input.missing.length && hasMatches) components.push({ type: ComponentType.Separator, divider: true, spacing: 1 });
  if (hasMatches) {
    components.push(text(input.kind === "bug"
      ? "### 👀 Seen this before?\n-# Tap **Same** and I'll merge them: one report, everyone's details."
      : "### 💡 Already suggested?\n-# Tap **Same** and 👍 the original: votes decide what gets built."));
    const icon = input.kind === "bug" ? "🐛" : "💡";
    for (const post of posts) components.push(section(`${icon} <#${post.id}>`, button("Same", `${PREFIX}post:${post.id}`)));
    for (const issue of issues) {
      components.push(section(`🔗 [GitHub #${issue.number} · ${short(issue.title, 50)}](<${issue.url}>)${issue.closed ? " · closed" : ""}`, button("Same", `${PREFIX}issue:${issue.number}`)));
    }
    const all = posts.length + issues.length > 1 && posts.length
      ? [button("All the same", `${PREFIX}all:${posts.map((post) => post.id).join(",")}${issues[0] ? `:${issues[0].number}` : ""}`, ButtonStyle.Secondary, "🔗")]
      : [];
    components.push({ type: ComponentType.ActionRow, components: [...all, button("Not a duplicate", `${PREFIX}no`, ButtonStyle.Primary, "🙅")] });
  }
  return [{ type: ComponentType.Container, accent_color: hasMatches ? COLORS.sun : COLORS.forest, components }] as unknown as APIMessageTopLevelComponent[];
}

export function parseConfirmation(customId: string): Confirmation | undefined {
  if (!customId.startsWith(PREFIX)) return undefined;
  const [kind, value, extra] = customId.slice(PREFIX.length).split(":");
  if (kind === "no") return { kind: "no" };
  if (kind === "post" && value && /^\d{17,20}$/.test(value)) return { kind: "post", id: value };
  if (kind === "issue" && value && /^\d+$/.test(value)) return { kind: "issue", number: Number.parseInt(value, 10) };
  if (kind === "all" && value) {
    const ids = value.split(",").filter((id) => /^\d{17,20}$/.test(id));
    if (!ids.length) return undefined;
    return { kind: "all", ids, ...(extra && /^\d+$/.test(extra) ? { issue: Number.parseInt(extra, 10) } : {}) };
  }
  return undefined;
}

export function resolvedCard(components: unknown[], result: string): APIMessageTopLevelComponent[] {
  const resolve = (component: Component): Component | undefined => {
    if (component.type === ComponentType.ActionRow) return undefined;
    if (component.type === ComponentType.Section) {
      return text(((component.components as Component[]) ?? []).map((item) => String(item.content ?? "")).join("\n"));
    }
    if (component.type === ComponentType.Container) {
      const inner = ((component.components as Component[]) ?? []).map(resolve).filter((item): item is Component => Boolean(item));
      return { ...component, components: [...inner, text(result)] };
    }
    return component;
  };
  return (components as Component[]).map(resolve).filter((item): item is Component => Boolean(item)) as unknown as APIMessageTopLevelComponent[];
}

export async function handleConfirmation(interaction: ButtonInteraction, config: CommunityConfig): Promise<void> {
  const choice = parseConfirmation(interaction.customId);
  const thread = forumThread(interaction, [config.bugsForum, config.ideasForum]);
  if (!choice || !thread) return;
  const allowed = interaction.user.id === thread.ownerId || interaction.memberPermissions?.has(PermissionFlagsBits.ManageThreads);
  if (!allowed) {
    await interaction.reply({ content: "Only the author of this post or the team can answer this 🙂", flags: MessageFlags.Ephemeral });
    return;
  }

  const current = interaction.message.components.map((component) => component.toJSON());
  const isCard = interaction.message.flags.has(MessageFlags.IsComponentsV2);
  const done = (result: string) => interaction.update({ components: isCard ? resolvedCard(current, result) : [] });

  if (choice.kind === "no") {
    await done("👍 **Not a duplicate**, kept open.");
    await thread.setAppliedTags(tagIds(thread, [], [config.possibleDuplicateTag])).catch(() => undefined);
    return;
  }
  if (choice.kind === "issue") {
    const url = await getIssue(choice.number, config.githubToken).then((issue) => issue.html_url).catch(() => undefined);
    await done(`🔗 **Tracked** on GitHub #${choice.number}.`);
    if (url) await markTracked(thread, url, config);
    return;
  }

  const ids = choice.kind === "post" ? [choice.id] : choice.ids;
  const posts = [];
  for (const id of ids) {
    const post = await interaction.guild?.channels.fetch(id).catch(() => null);
    if (post?.isThread() && post.parentId === thread.parentId) posts.push(post);
  }
  const [original, ...others] = posts;
  if (!original) {
    await interaction.reply({ content: "That post is gone, I couldn't merge into it.", flags: MessageFlags.Ephemeral });
    return;
  }
  await done(`♻️ **Merged** into <#${original.id}>${others.length ? ` with ${others.map((post) => `<#${post.id}>`).join(", ")}` : ""}.`);
  await closeAsDuplicate(thread, original, config, others);
}

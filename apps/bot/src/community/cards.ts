import { ButtonStyle, ComponentType, type APIMessageTopLevelComponent } from "discord.js";
import { COLORS, LINKS } from "./config.js";

type Component = Record<string, unknown>;

const text = (content: string): Component => ({ type: ComponentType.TextDisplay, content });
const separator = (): Component => ({ type: ComponentType.Separator, divider: true, spacing: 1 });
const thumbnail = (url: string): Component => ({ type: ComponentType.Thumbnail, media: { url } });
const link = (label: string, url: string, emoji?: string): Component => ({
  type: ComponentType.Button,
  style: ButtonStyle.Link,
  label,
  url,
  ...(emoji ? { emoji: { name: emoji } } : {}),
});
const row = (...components: Component[]): Component => ({ type: ComponentType.ActionRow, components });
const section = (content: string, accessory: Component): Component => ({
  type: ComponentType.Section,
  components: [text(content)],
  accessory,
});
const card = (accent: number, ...components: Component[]): APIMessageTopLevelComponent[] =>
  [{ type: ComponentType.Container, accent_color: accent, components }] as unknown as APIMessageTopLevelComponent[];

export function downloadCard(): APIMessageTopLevelComponent[] {
  return card(
    COLORS.sun,
    section("## Get Ardia\nFree and open source, on every platform.", thumbnail(LINKS.icon)),
    separator(),
    row(
      link("Mac · Windows · Linux", LINKS.site, "🖥️"),
      link("iPhone (TestFlight)", LINKS.testflight, "📱"),
      link("Android", LINKS.android, "🤖"),
    ),
    section("🌙 **Nightly builds**: tomorrow's Ardia today. Wet paint, expect bugs.", link("Get nightly", LINKS.nightly)),
  );
}

interface CommandSummary {
  name: string;
  description: string;
}

export function helpCard(input: { commands: CommandSummary[]; staffCommands: CommandSummary[]; reportCommand: string }): APIMessageTopLevelComponent[] {
  const list = (commands: CommandSummary[]) => commands.map((command) => `\`/${command.name}\` ${command.description}`).join("\n");
  return card(
    COLORS.forest,
    text("## 🤖 What I can do"),
    separator(),
    text("### 💬 Ask me anything\nMention me with a question about Ardia. I look it up in the docs, the code, GitHub and past Discord threads."),
    text(`### ⌨️ Commands\n${list(input.commands)}`),
    text(`### 🐛 Bug spotted in a chat?\nRight-click the message → **Apps** → **${input.reportCommand}**. I'll turn it into a post in the bugs forum.`),
    ...(input.staffCommands.length ? [separator(), text(`### 🛡️ For the team\n${list(input.staffCommands)}`)] : []),
    text("-# Add `share:true` to /download to post it for everyone."),
  );
}

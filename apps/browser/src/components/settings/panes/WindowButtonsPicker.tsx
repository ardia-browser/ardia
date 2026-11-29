import { PopUp } from "../../ui";
import { useWindowButtonStyle } from "../../../state/windows/windowButtons";
import { updateSettings } from "../../../state/settings/actions";
import { windowButtonsChoosable } from "../../../lib/windowChrome";
import { Group, Row, SectionHeader } from "../Form";
import { windowButtonChoices, windowButtonDescription } from "../windowButtonCopy";

export function WindowButtonsPicker() {
  const windowButtons = useWindowButtonStyle();
  if (!windowButtonsChoosable) return null;
  return (
    <>
      <SectionHeader title="Window buttons" />
      <Group>
        <Row anchor="appearance.windowButtons" description={windowButtonDescription(windowButtons)}>
          <PopUp value={windowButtons} options={windowButtonChoices()} onChange={(v) => updateSettings({ windowButtons: v })} minWidth={180} />
        </Row>
      </Group>
    </>
  );
}

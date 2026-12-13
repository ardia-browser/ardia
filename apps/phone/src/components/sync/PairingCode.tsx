import { useEffect, useRef, useState } from "react";
import { Keyboard, Modal, Platform, StyleSheet, Text, TextInput, View } from "react-native";
import { dismissWords } from "../../lib/sharedWords";
import { sync } from "../../platform/sync";
import { haptic } from "../../state/app/haptics";
import { countPublicUsage } from "../../state/telemetry/telemetry";
import { BarButton, SettingsPage } from "../settings/SettingsKit";
import { ActionButton, font, radius, settingsLayout, space, useReduceMotion, useTheme } from "../ui";

export const pairingTitle = "Enter Pairing Code";
export const pairingHint = "On your computer, open Ardia Sync, choose Connect Another Device, then Get Pairing Code.";

export function PairingCode({ visible = true, onClose, onConnected, onDismiss }: { visible?: boolean; onClose: () => void; onConnected: () => void; onDismiss?: () => void }) {
  const theme = useTheme();
  const reduceMotion = useReduceMotion();
  const [code, setCode] = useState("");
  const [waiting, setWaiting] = useState(false);
  const [failed, setFailed] = useState(false);
  const pending = useRef(false);
  const valid = /^[A-HJ-NP-Z2-9]{6}$/.test(code);

  const cancel = () => {
    if (!pending.current) return;
    pending.current = false;
    void sync.cancelPairingJoin().catch(() => undefined);
  };
  useEffect(() => cancel, []);

  const close = () => {
    cancel();
    onClose();
  };
  const join = async () => {
    if (!valid || pending.current) return;
    pending.current = true;
    Keyboard.dismiss();
    setFailed(false);
    setWaiting(true);
    try {
      await sync.joinWithPairingCode(code);
    } catch {
      if (!pending.current) return;
      pending.current = false;
      setWaiting(false);
      setFailed(true);
      countPublicUsage("sync_pairing_failed");
      haptic("error");
      return;
    }
    if (!pending.current) return;
    pending.current = false;
    countPublicUsage("sync_pairing_completed");
    onConnected();
  };

  return (
    <Modal visible={visible} presentationStyle="fullScreen" animationType={reduceMotion ? "fade" : "slide"} onRequestClose={close} onDismiss={onDismiss}>
      <SettingsPage title={pairingTitle} leading={<BarButton title={dismissWords.cancel} onPress={close} />} onClose={Platform.OS === "android" ? close : undefined} dismissesKeyboard>
        <View style={styles.content}>
          <Text accessibilityLiveRegion="polite" style={[font.body, { color: theme.secondaryLabel }]}>
            {waiting ? "Approve this phone on your computer to finish connecting." : pairingHint}
          </Text>
          <TextInput
            accessibilityLabel="Six-character pairing code"
            autoFocus
            autoCapitalize="characters"
            autoCorrect={false}
            autoComplete="off"
            spellCheck={false}
            editable={!waiting}
            value={code}
            onChangeText={(value) => {
              setCode(value.replace(/[\s-]/g, "").toUpperCase());
              setFailed(false);
            }}
            returnKeyType="go"
            onSubmitEditing={() => void join()}
            style={[font.title2, styles.input, { backgroundColor: theme.groupFill, color: theme.label }]}
          />
          {failed ? <Text accessibilityRole="alert" style={[font.footnote, { color: theme.destructive }]}>Couldn’t connect. Check your connection and get a new code on your computer.</Text> : null}
          <ActionButton title={waiting ? "Waiting for Approval…" : "Connect"} variant="filled" tone="accent" stretch disabled={waiting || !valid} onPress={() => void join()} />
        </View>
      </SettingsPage>
    </Modal>
  );
}

const styles = StyleSheet.create({
  content: { gap: space.l, paddingHorizontal: space.l },
  input: { textAlign: "center", borderRadius: radius.card, padding: settingsLayout.rowInset, letterSpacing: space.xs },
});

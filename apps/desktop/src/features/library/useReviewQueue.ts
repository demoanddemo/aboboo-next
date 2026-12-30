import { useEffect, useState } from "react";
import { commands, type HardSentenceViewDto, type FocusViewDto } from "../../bindings.js";

export function useReviewQueue() {
  const [attempts, setAttempts] = useState<FocusViewDto[]>([]);
  const [focusError, setFocusError] = useState(false);
  const [hardSentences, setHardSentences] = useState<HardSentenceViewDto[]>([]);
  // LIB-072: a failed source leaves the other queues available.
  useEffect(() => {
    void commands.getHardSentences().then(setHardSentences).catch(() => { setFocusError(true); });
    void commands.focusReview().then(setAttempts).catch(() => { setFocusError(true); });
  }, []);
  return { attempts, hardSentences, focusError };
}

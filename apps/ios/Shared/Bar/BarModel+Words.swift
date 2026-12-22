import Foundation

/// Getting the words where they belong, and back.
extension BarModel {
    enum Goal: Equatable {
        /// The words so far, while the user talks.
        case live
        /// The final text.
        case final
        /// The words as they were said, in place of the final text.
        case undo
        /// Nothing: the user cancelled.
        case remove
        case restore
    }

    func write(_ goal: Goal) {
        guard let take else { return }
        writing = nil
        alarms.clear(.write)
        take.look(at: parts.field)
        if goal == .final { take.refresh(in: parts.field) }
        let text = switch goal {
        case .live: take.words
        case .final: take.text ?? take.words
        case .undo, .restore: take.heard ?? take.words
        case .remove: ""
        }
        switch take.live.write(text, to: parts.field, at: now) {
        case .waiting:
            writing = goal
            alarms[.write] = now + 0.05
        case .written: written(goal, take)
        case .lost: lost(goal, take)
        }
    }

    private func written(_ goal: Goal, _ take: Take) {
        switch goal {
        case .live, .remove: break
        case .final where take.ending == .kept:
            take.markDelivered()
            endStepBack()
        case .final:
            take.markDelivered()
            state = .inserted(wasInterrupted: take.wasInterrupted)
            alarms[.confirmation] = now + Tokens.Seconds.confirmation
            alarms[.stepBack] = now + stepBackTime
            parts.practiced(take.wasHeld ? .hold : .dictate)
            parts.feel(.inserted)
            parts.announce("\(BarCopy.inserted). \(take.text ?? "")")
        case .undo:
            parts.practiced(.undo)
            endStepBack()
        case .restore:
            take.markDelivered()
            unplaced = nil
            endStepBack()
        }
    }

    private func lost(_ goal: Goal, _ take: Take) {
        switch goal {
        case .live:
            if take.wasSent(from: parts.field) { return endAsSent(take) }
            guard var talk = state.talk else { return }
            talk.wordsInBar = true
            setTalk(talk)
        case .final:
            if take.wasSent(from: parts.field) { return endAsSent(take) }
            show(.wordsSafe(afterClosing: false))
        // The words are still in the field, so there is nothing to offer.
        case .remove, .undo: endStepBack()
        case .restore:
            take.text = take.heard
            show(.wordsSafe(afterClosing: false))
        }
    }

    // MARK: The final text

    /// The rules’ text, or the words themselves when the rules leave nothing of them.
    func wordsByRules(_ heard: String) -> String {
        let text = parts.rules(heard, mode)
        return text.isEmpty ? heard : text
    }

    func clean(_ take: Take) {
        let heard = take.heard ?? take.words
        let isSpoken = take.ending == .kept
        let quick = isSpoken ? heard : wordsByRules(heard)
        take.text = quick
        take.save(text: quick, mode: mode)
        if isSpoken || mode == "raw" { return place(take) }

        alarms[.rewriterBudget] = now + Limit.rewriter
        cleaning += 1
        let (clean, mode) = (parts.clean, mode)
        Task {
            let text = await clean(heard, mode)
            self.cleaning -= 1
            guard !take.isPlaced else { return }
            if !text.isEmpty, text != quick {
                take.text = text
                take.save(text: text, mode: mode)
            }
            self.place(take)
        }
    }

    /// The final text is decided. Puts it where the dictation’s end says.
    func place(_ take: Take) {
        guard !take.isPlaced else { return }
        take.isPlaced = true
        if take === self.take { alarms.clear(.rewriterBudget, .rewriting) }
        switch take.ending {
        case .stopped, .kept, nil:
            if take === self.take { write(.final) }
        case .sent: endAsSent(take)
        case .typedOver:
            if take.live.typed.trimmingCharacters(in: .whitespaces) == take.heard {
                take.markDelivered()
            } else {
                unplaced = take
                guard take.live.typed.isEmpty, self.take == nil, state == .rest else { return }
                self.take = take
                show(.wordsSafe(afterClosing: false))
            }
        case .hidden: parts.leftovers.take = take
        }
    }

    func keepAsSpoken() {
        guard let take else { return }
        take.ending = .kept
        alarms.clear(.rewriting)
        state = .finishing()
        if let heard = take.heard {
            take.text = heard
            take.save(text: heard, mode: mode)
            if take.isPlaced { write(.final) } else { place(take) }
        } else {
            alarms[.result] = min(alarms[.result] ?? .infinity, now + 1)
        }
    }

    func typeOverCleaning(_ take: Take) {
        take.ending = .typedOver
        self.take = nil
        state = .rest
        alarms.clear(.rewriting, .rewriterBudget)
        if take.isPlaced {
            // It was waiting for the field, and now the field has moved on.
            take.isPlaced = false
            place(take)
        }
    }

    // MARK: Taking the last step back

    func stepBack() {
        switch state {
        case .inserted, .undoable: write(.undo)
        case .cancelled: write(.restore)
        default: break
        }
    }

    /// For VoiceOver, while the text can still be taken back.
    func readText() {
        if let text = take?.text { parts.announce(text) }
    }

    // MARK: The field

    func lookAtField() {
        guard let take else { return }
        take.look(at: parts.field)
        switch state {
        case .opening, .listening, .finishing:
            if take.wasSent(from: parts.field) {
                if alarms[.emptied] == nil { alarms[.emptied] = now + 0.3 }
            } else {
                alarms.clear(.emptied)
            }
        case .inserted, .undoable, .cancelled:
            if parts.field.fieldID != take.fieldID {
                endStepBack()
            } else if !take.live.typed.isEmpty, !take.isShown(in: parts.field) {
                if alarms[.moved] == nil { alarms[.moved] = now + 0.5 }
            }
        case .rest, .notice, .fullAccessSteps: break
        }
    }

    func endIfSent() {
        guard let take, take.wasSent(from: parts.field) else { return }
        endAsSent(take)
    }

    /// The message went out with our words in it. The rest of them goes to History.
    private func endAsSent(_ take: Take) {
        if take === self.take, state.talk != nil { return close(take, .sent) }
        take.ending = .sent
        guard take.heard != nil else { return }
        take.markDelivered()
        if take === self.take { endStepBack() }
    }

    // MARK: Notices

    func show(_ notice: Notice) {
        alarms.clear(.confirmation, .stepBack, .rewriting, .emptied, .moved)
        isChoosingMode = false
        state = .notice(notice)
        switch notice {
        case .wordsSafe:
            alarms[.notice] = now + Limit.noticeStays
            parts.feel(.warning)
        case .nothingHeard: parts.feel(.warning)
        default: break
        }
        let copy = BarCopy.text(for: notice)
        parts.announce("\(copy.title). \(copy.line)")
    }

    func showDownload(_ percent: Int?, _ isRunning: Bool) {
        let isShowing = if case .notice(.languageDownloading, _) = state { true } else { false }
        if isRunning {
            if isShowing {
                state = .notice(.languageDownloading(percent: percent))
            } else if state == .rest || state == .notice(.languageMissing) {
                show(.languageDownloading(percent: percent))
            }
        } else if isShowing {
            state = .rest
        }
    }

    func pressNoticeButton() {
        if state == .fullAccessSteps { return parts.open(.settings) }
        guard case .notice(let notice, _) = state, let button = notice.button else { return }
        switch button {
        case .showSteps: state = .fullAccessSteps
        case .dictate: start()
        case .insert: insertSafeWords()
        case .open(let destination):
            alarms[.appOpens] = now + 1
            parts.open(destination)
        }
    }

    private func insertSafeWords() {
        guard let take else { return }
        alarms.clear(.notice)
        let text = take.text ?? take.words
        // The spoken words may still be where they were, and then the final text replaces them.
        if take.live.typed.isEmpty || take.live.write(text, to: parts.field, at: now) != .written {
            take.live = LiveField(field: parts.field, allowsLive: true)
            _ = take.live.write(text, to: parts.field, at: now)
        }
        take.fieldID = parts.field.fieldID
        take.ending = .stopped
        unplaced = nil
        written(.final, take)
    }
}

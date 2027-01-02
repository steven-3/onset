import Foundation

/// Getting the words where they belong, and back.
extension BarModel {
    enum Goal: Equatable {
        /// The words so far, while the user talks.
        case live
        /// The final text.
        case final
        /// The same, because the user asked for it: wherever the cursor is.
        case insert
        /// The words as they were said, in place of the final text.
        case undo
        /// Nothing: the user cancelled.
        case remove
        case restore

        var isLast: Bool { self != .live }
    }

    func write(_ goal: Goal) {
        guard let take else { return }
        writing = nil
        alarms.clear(.write)
        let allowed = take.mayGo(into: parts.field)
        if goal == .live, !allowed || !take.canWriteLive(in: parts.field) { return moveWordsToBar() }
        guard allowed else {
            unplaced = take
            return endStepBack()
        }
        take.look(at: parts.field)
        if goal == .final {
            take.refresh(in: parts.field)
            if take.live.isCut, take.live.isLost { take.live.lookAgain() }
        }
        let text = switch goal {
        case .live: take.words
        case .final, .insert: take.text ?? take.words
        case .undo, .restore: take.heard ?? take.words
        case .remove: ""
        }
        let result = take.live.write(text, to: parts.field, at: now, isLast: goal.isLast)
        // Whatever stops this now, the words are still on offer.
        if take.live.isCut { take.markDelivered(false) }
        switch result {
        case .waiting:
            writing = goal
            alarms[.write] = now + 0.05
        case .written: written(goal, take)
        case .lost: lost(goal, take)
        }
    }

    private func written(_ goal: Goal, _ take: Take) {
        take.wordsInField = goal == .remove ? "" : take.heard ?? take.words
        switch goal {
        case .live, .remove: break
        case .final where take.ending == .kept:
            take.markDelivered()
            endStepBack()
        case .final, .insert:
            take.markDelivered()
            state = .inserted(wasInterrupted: take.wasInterrupted)
            follow(take)
            alarms[.confirmation] = now + Tokens.Seconds.confirmation
            alarms[.stepBack] = now + stepBackTime
            parts.practiced(take.wasHeld ? .hold : .dictate)
            parts.feel(.inserted)
            parts.announce("\(BarCopy.inserted). \(take.text ?? "")")
        case .undo:
            take.markDelivered()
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
            moveWordsToBar()
        case .final:
            if take.wasSent(from: parts.field) { return endAsSent(take) }
            show(.wordsSafe(afterClosing: false))
        case .insert:
            guard parts.field.fieldID == take.fieldID else { return show(.wordsSafe(afterClosing: false)) }
            take.live = LiveField(field: parts.field, allowsLive: true)
            write(.insert)
        // Some of the words are gone from the field. Restore has them all.
        case .remove where take.live.isCut: break
        case .undo where take.live.isCut, .restore:
            take.text = take.heard
            show(.wordsSafe(afterClosing: false))
        // The words are still in the field, so there is nothing to offer.
        case .remove, .undo: endStepBack()
        }
    }

    func moveWordsToBar() {
        guard var talk = state.talk else { return }
        talk.wordsInBar = true
        setTalk(talk)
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
        // Some may have been inserted before the last ones came.
        if !take.isAllInField { take.markDelivered(false) }
        switch take.ending {
        case .stopped, .kept, nil:
            if let bar = take.bar, bar.take === take { bar.write(.final) } else { offerTheRest(of: take) }
        case .sent: endAsSent(take)
        case .typedOver:
            if take.live.typed.trimmingCharacters(in: .whitespaces) == take.heard {
                take.markDelivered()
            } else {
                unplaced = take
                guard take.live.typed.isEmpty || take.live.isCut, self.take == nil, state == .rest else { return }
                self.take = take
                show(.wordsSafe(afterClosing: false))
            }
        case .hidden: if !take.isDelivered { parts.leftovers.take = take }
        }
    }

    /// The field gets no more of this dictation. If words came too late for it, Insert last has them all.
    private func offerTheRest(of take: Take) {
        if take.isAllInField { return take.markDelivered() }
        take.markDelivered(false)
        unplaced = take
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
        guard state.side != nil else { return }
        // The time for it must not run out half way.
        alarms.clear(.stepBack)
        if state.side == .undo { return write(.undo) }
        take?.live.lookAgain()
        write(.restore)
    }

    /// For VoiceOver, while the text can still be taken back.
    func readText() {
        if let take, take.mayGo(into: parts.field), let text = take.text { parts.announce(text) }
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
            } else if writing == nil, !take.live.typed.isEmpty, !take.isShown(in: parts.field) {
                if alarms[.moved] == nil { alarms[.moved] = now + 0.5 }
            }
        case .notice(.wordsSafe, _): if !take.mayGo(into: parts.field) { endStepBack() }
        case .rest, .notice, .fullAccessSteps: break
        }
    }

    func endIfSent() {
        guard let take, take.wasSent(from: parts.field) else { return }
        endAsSent(take)
    }

    /// The message went out with our words in it. The rest of them goes to History and Insert last.
    private func endAsSent(_ take: Take) {
        if take === self.take, state.talk != nil { return close(take, .sent) }
        take.ending = .sent
        guard take.heard != nil else { return }
        offerTheRest(of: take)
        if take === self.take { endStepBack() }
    }

    // MARK: Notices

    func show(_ notice: Notice) {
        // No button puts them into another field than the one they were spoken for.
        if case .wordsSafe = notice, let take, !take.mayGo(into: parts.field) {
            unplaced = take
            return endStepBack()
        }
        alarms.clear(.confirmation, .stepBack, .rewriting, .emptied, .moved)
        isChoosingMode = false
        state = .notice(notice)
        switch notice {
        case .wordsSafe:
            alarms[.notice] = now + Limit.noticeStays
            parts.feel(.warning)
        case .nothingHeard: parts.feel(.warning)
        case .learned: alarms[.notice] = now + stepBackTime
        default: break
        }
        let copy = BarCopy.text(for: notice)
        parts.announce("\(copy.title). \(copy.line)")
    }

    func pressNoticeButton() {
        if state == .fullAccessSteps { return parts.open(.settings) }
        guard case .notice(let notice, _) = state, let button = notice.button else { return }
        switch button {
        case .showSteps: state = .fullAccessSteps
        case .dictate: start()
        case .insert: insertSafeWords()
        case .forget(let learned): forget(learned)
        case .open(let destination):
            alarms[.appOpens] = now + 1
            // Only the keyboard knows what kind of field the words are for.
            parts.open(destination == .dictation && parts.field.isPrivate ? .privateDictation : destination)
        }
    }

    private func insertSafeWords() {
        guard let take, take.mayGo(into: parts.field) else { return endStepBack() }
        alarms.clear(.notice)
        take.fieldID = parts.field.fieldID
        take.ending = .stopped
        unplaced = nil
        // The spoken words may still be where they were, and then the final text replaces them.
        if take.isShown(in: parts.field) {
            take.live.lookAgain()
        } else {
            take.live = LiveField(field: parts.field, allowsLive: true)
        }
        write(.insert)
    }
}

// arch/cohere_v2/names.cpp - see names.h.

#include "names.h"

#include <algorithm>
#include <cctype>

namespace transcribe::cohere_v2 {

namespace {

// How much less likely than the model's own pieces those of a name may be, in logits: the first one
// the list changes, and all of them together. Chosen on 407 clips of company calls and system
// voices with lists of 50 words, where a wider limit began to bring in names nobody said, and
// checked on other speakers and names.
constexpr float kBegin = 4.0f;
constexpr float kAll   = 6.0f;
// Pieces the name may stand in for, besides as many as it has itself.
constexpr size_t kMostPieces = 8;

}  // namespace

int NameList::child(int node, int32_t token) const {
    for (const auto & [piece, to] : nodes_[static_cast<size_t>(node)].next) {
        if (piece == token) {
            return to;
        }
    }
    return -1;
}

// Where `token` leads: on in the name, into another one, or out of the list.
void NameList::move(Cursor & c, int32_t token) const {
    int to = child(c.node, token);
    if (c.node == 0 || to < 0) {
        to     = child(0, token);
        c.head = token;
    }
    c.node = std::max(to, 0);
}

bool NameList::starts_word(int32_t token) const {
    return text_->token(token).compare(0, 3, "\xE2\x96\x81") == 0;
}

// Whether what stands before `token` is a whole word.
bool NameList::ends_word(int32_t token) const {
    if (text_->is_special(token) || starts_word(token)) {
        return true;
    }
    const std::string & piece = text_->token(token);
    const auto          c     = piece.empty() ? 0 : static_cast<unsigned char>(piece[0]);
    // "<0xE9>" is a byte of a letter.
    return c < 0x80 && !std::isalnum(c) && c != '<';
}

size_t NameList::letters(int32_t token) const {
    const std::string & piece = text_->token(token);
    const auto          skip  = piece.begin() + (starts_word(token) ? 3 : 0);
    return static_cast<size_t>(std::count_if(skip, piece.end(), [](char c) {
        const auto u = static_cast<unsigned char>(c);
        return u >= 0x80 || std::isalnum(u);
    }));
}

void NameList::build(const TextProcessor & text, const char * const * names, int n) {
    text_ = &text;
    nodes_.assign(1, Node{});
    auto add = [&](const std::string & name) {
        const std::vector<int32_t> pieces = text.encode(name);
        if (std::any_of(pieces.begin(), pieces.end(), [&](int32_t piece) { return text.is_special(piece); })) {
            return;
        }
        int node = 0;
        for (const int32_t piece : pieces) {
            int to = child(node, piece);
            if (to < 0) {
                to = static_cast<int>(nodes_.size());
                nodes_.push_back(Node{});
                nodes_[static_cast<size_t>(node)].next.emplace_back(piece, to);
            }
            node = to;
        }
        nodes_[static_cast<size_t>(node)].whole = node != 0;
    };
    for (int i = 0; i < n; ++i) {
        std::string name = names[i];
        // "C" and "UI" sound like words that are said all the time.
        if (name.size() < 3) {
            continue;
        }
        add(name);
        // The word that is spelled like the name keeps its small letter: "linear" and "Linear"
        // are both as likely as the model finds them.
        const auto c = static_cast<unsigned char>(name[0]);
        if (c < 0x80 && std::isalpha(c)) {
            name[0] = static_cast<char>(std::isupper(c) ? std::tolower(c) : std::toupper(c));
            add(name);
        }
    }
}

// The name is not taken. What the model wanted goes where it was begun.
NameList::Choice NameList::leave(Cursor & c) const {
    const Choice back{ c.instead, true, c.at };
    Cursor       after;
    after.node = c.node_at;
    after.head = c.head;
    move(after, c.instead);
    c = after;
    return back;
}

NameList::Choice NameList::check(Cursor & c, const float * logits, int32_t best) const {
    if (best == c.follows) {
        size_t of_name = 0;
        for (const int32_t piece : c.name) {
            of_name += letters(piece);
        }
        if (c.letters > 2 * of_name + 3) {
            return leave(c);
        }
        c.doing = Cursor::Doing::Taking;
        c.done  = 1;
        return Choice{ c.name[0], true, c.at };
    }
    const bool better_place = starts_word(best) && logits[c.head] > logits[best] - kBegin;
    if (better_place || text_->is_special(best) || c.done > c.name.size() + kMostPieces) {
        return leave(c);
    }
    c.done += 1;
    c.letters += letters(best);
    return Choice{ best, false, 0 };
}

NameList::Choice NameList::choose(Cursor & c, const float * logits, int32_t best, size_t length) const {
    if (c.doing == Cursor::Doing::Checking) {
        return check(c, logits, best);
    }
    if (c.doing == Cursor::Doing::Taking) {
        if (c.done < c.name.size()) {
            return Choice{ c.name[c.done++], false, 0 };
        }
        c.doing = Cursor::Doing::Listening;
    }
    const bool trying = c.doing == Cursor::Doing::Trying;
    const bool whole  = nodes_[static_cast<size_t>(c.node)].whole;
    int32_t    token  = best;
    if (child(c.node, best) < 0 && (trying || child(0, best) < 0)) {
        float least    = logits[best] - (trying ? kAll - c.cost : kBegin);
        auto  try_from = [&](int node) {
            for (const auto & [piece, to] : nodes_[static_cast<size_t>(node)].next) {
                if (logits[piece] > least) {
                    least = logits[piece];
                    token = piece;
                }
            }
        };
        if (c.node != 0) {
            try_from(c.node);
        }
        // A name begins only where the model begins a word. Anywhere else it would be put in.
        if (!trying && starts_word(best)) {
            try_from(0);
        }
    }
    if (trying && whole && ends_word(best) && best != c.instead) {
        c.doing   = Cursor::Doing::Checking;
        c.follows = best;
        c.done    = 1;
        c.letters = letters(c.instead);
        return Choice{ c.instead, true, c.at };
    }
    if (trying && child(c.node, token) < 0) {
        return leave(c);
    }
    if (!trying && token != best) {
        c.doing   = Cursor::Doing::Trying;
        c.at      = length;
        c.node_at = c.node;
        c.instead = best;
        c.cost    = 0.0f;
        c.name.clear();
    }
    if (c.doing == Cursor::Doing::Trying) {
        c.cost += logits[best] - logits[token];
        c.name.push_back(token);
    }
    move(c, token);
    return Choice{ token, false, 0 };
}

}  // namespace transcribe::cohere_v2

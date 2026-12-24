// arch/cohere_v2/names.h - names the caller expects, for greedy decoding.
//
// Where the model wavers between a word of its own and one of a listed name,
// the name is tried. Once the whole name has come out, the decoder goes back
// and writes what the model wanted there, up to the word that also followed
// the name. That is what the name would stand in for, and the name is taken
// only when it is about as long and nothing in it is a better place for the
// name. So a list puts in whole listed names and nothing else, and leaves no
// word out: "Thank you, Madam President" does not become "Madam President".
// With no list decoding is bit-exact.

#pragma once

#include "text.h"

#include <cstdint>
#include <string>
#include <utility>
#include <vector>

namespace transcribe::cohere_v2 {

class NameList {
  public:
    void build(const TextProcessor & text, const char * const * names, int n);

    bool empty() const { return nodes_.size() <= 1; }

    // Where one stream stands.
    struct Cursor {
        enum class Doing {
            Listening,
            Trying,    // the list changed a piece, and the name is not whole yet
            Checking,  // writes what the model wanted, to see what the name stands in for
            Taking,    // writes the name once more, to stay
        };
        Doing                doing = Doing::Listening;
        int                  node  = 0;  // how far a name has come out; 0 is none
        int32_t              head  = 0;  // the first piece of that name
        // Where the list changed the first piece, and what the model wanted there.
        size_t               at      = 0;
        int                  node_at = 0;
        int32_t              instead = 0;
        float                cost    = 0.0f;  // how much less likely than the model's own pieces
        std::vector<int32_t> name;            // its pieces from `at` on
        int32_t              follows = 0;     // the piece after it
        size_t               done    = 0;     // pieces written of what is checked or taken
        size_t               letters = 0;     // in what is checked
    };

    struct Choice {
        int32_t token = 0;
        bool    back  = false;  // drop the pieces from `at` on first; `token` goes there
        size_t  at    = 0;
    };

    // The piece that follows `length` written ones. `best` is the model's own.
    Choice choose(Cursor & c, const float * logits, int32_t best, size_t length) const;

  private:
    struct Node {
        std::vector<std::pair<int32_t, int>> next;
        bool                                 whole = false;
    };

    int    child(int node, int32_t token) const;
    void   move(Cursor & c, int32_t token) const;
    bool   starts_word(int32_t token) const;
    bool   ends_word(int32_t token) const;
    size_t letters(int32_t token) const;
    Choice leave(Cursor & c) const;
    Choice check(Cursor & c, const float * logits, int32_t best) const;

    const TextProcessor * text_ = nullptr;
    std::vector<Node>     nodes_;
};

}  // namespace transcribe::cohere_v2

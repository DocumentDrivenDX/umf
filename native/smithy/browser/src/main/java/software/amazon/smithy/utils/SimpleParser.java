/*
 * Copyright Amazon.com, Inc. or its affiliates. All Rights Reserved.
 * SPDX-License-Identifier: Apache-2.0
 */
package software.amazon.smithy.utils;

import java.nio.CharBuffer;
import java.util.Objects;
import java.util.function.IntPredicate;
import java.util.function.Predicate;

public class SimpleParser {

    public static final char EOF = Character.MIN_VALUE;

    private final CharSequence input;
    private final char[] chars;
    private final int length;
    private final int maxNestingLevel;
    private int position = 0;
    private int line = 1;
    private int column = 1;
    private int nestingLevel = 0;

    public SimpleParser(CharSequence expression) {
        this(expression, 0);
    }

    public SimpleParser(CharSequence input, int maxNestingLevel) {
        this.input = Objects.requireNonNull(input, "expression must not be null");
        this.length = input.length();
        if (input instanceof String) {
            this.chars = ((String) input).toCharArray();
        } else {
            this.chars = new char[length];
            for (int i = 0; i < length; i++) {
                this.chars[i] = input.charAt(i);
            }
        }
        this.maxNestingLevel = maxNestingLevel;

        if (maxNestingLevel < 0) {
            throw new IllegalArgumentException("maxNestingLevel must be >= 0");
        }
    }

    public final CharSequence input() {
        return input;
    }

    @Deprecated
    public final String expression() {
        return input.toString();
    }

    public final int position() {
        return position;
    }

    public final int line() {
        return line;
    }

    public final int column() {
        return column;
    }

    public final void rewind(int position, int line, int column) {
        this.column = column;
        this.line = line;
        this.position = position;
    }

    public final boolean eof() {
        return position >= length;
    }

    public final char peek() {
        return peek(0);
    }

    public final char peek(int offset) {
        int target = position + offset;
        if (target >= length || target < 0) {
            return EOF;
        }

        return chars[target];
    }

    public final char expect(char token) {
        if (peek() == token) {
            skip();
            return token;
        }

        throw syntax(String.format("Expected: '%s', but found '%s'", token, peekSingleCharForMessage()));
    }

    public final String peekSingleCharForMessage() {
        char peek = peek();
        return peek == EOF ? "[EOF]" : String.valueOf(peek);
    }

    public final char expect(char... tokens) {
        for (char token : tokens) {
            if (peek() == token) {
                skip();
                return token;
            }
        }

        StringBuilder message = new StringBuilder("Found '")
                .append(peekSingleCharForMessage())
                .append("', but expected one of the following tokens:");
        for (char c : tokens) {
            message.append(' ').append('\'').append(c).append('\'');
        }

        throw syntax(message.toString());
    }

    public RuntimeException syntax(String message) {
        return new RuntimeException("Syntax error at line " + line() + ", column " + column() + ": " + message);
    }

    public void ws() {
        while (isWhitespace(peek())) {
            skip();
        }
    }

    private boolean isWhitespace(char c) {
        return c == ' ' || c == '\t' || c == '\r' || c == '\n';
    }

    public void sp() {
        while (isSpace(peek())) {
            skip();
        }
    }

    private boolean isSpace(char c) {
        return c == ' ' || c == '\t';
    }

    public void br() {
        sp();

        if (eof()) {
            return;
        }

        char c = peek();
        if (c == '\n' || c == '\r') {
            skip();
        } else {
            throw syntax("Expected a line break, but found '" + c + "'");
        }
    }

    public void skip() {
        if (eof()) {
            return;
        }

        switch (chars[position]) {
            case '\r':
                if (peek(1) == '\n') {
                    position++;
                }
                line++;
                column = 1;
                break;
            case '\n':
                line++;
                column = 1;
                break;
            default:
                column++;
        }

        position++;
    }

    public final void skipNonNewline() {
        if (eof()) {
            return;
        }

        position++;
        column++;
    }

    public void consumeRemainingCharactersOnLine() {
        char ch = peek();
        while (ch != EOF && ch != '\n' && ch != '\r') {
            skip();
            ch = peek();
        }
    }

    public final String sliceFrom(int start) {
        return new String(chars, start, position - start);
    }

    public final boolean sliceEquals(int start, String candidate) {
        int len = position - start;
        if (candidate.length() != len) {
            return false;
        }
        for (int i = 0; i < len; i++) {
            if (chars[start + i] != candidate.charAt(i)) {
                return false;
            }
        }
        return true;
    }

    public final int sliceMatches(int start, SliceMatcher matcher) {
        return matcher.match(chars, start, position - start);
    }

    public final CharSequence borrowSliceFrom(int start) {
        return input.subSequence(start, position).toString();
    }

    public final CharSequence borrowSliceFrom(int start, int removeRight) {
        return input.subSequence(start, position - removeRight).toString();
    }

    @Deprecated
    public final int consumeUntilNoLongerMatches(Predicate<Character> predicate) {
        int startPosition = position;
        char ch = peek();
        while (ch != EOF && predicate.test(ch)) {
            skip();
            ch = peek();
        }
        return position - startPosition;
    }

    public final int consumeWhile(IntPredicate predicate) {
        int startPosition = position;
        char ch = peek();
        while (ch != EOF && predicate.test(ch)) {
            skip();
            ch = peek();
        }
        return position - startPosition;
    }

    public final void increaseNestingLevel() {
        nestingLevel++;

        if (maxNestingLevel > 0 && nestingLevel > maxNestingLevel) {
            throw syntax("Parser exceeded the maximum allowed depth of " + maxNestingLevel);
        }
    }

    public final void decreaseNestingLevel() {
        nestingLevel--;

        if (nestingLevel < 0) {
            throw syntax("Invalid parser state. Nesting level set to -1");
        }
    }

    public int nestingLevel() {
        return nestingLevel;
    }
}

/*
 * Copyright Amazon.com, Inc. or its affiliates. All Rights Reserved.
 * SPDX-License-Identifier: Apache-2.0
 */
package software.amazon.smithy.model.loader;

import java.nio.CharBuffer;
import java.util.Iterator;
import software.amazon.smithy.model.SourceLocation;

public interface IdlTokenizer extends Iterator<IdlToken> {

    static IdlTokenizer create(CharSequence model) {
        return create(SourceLocation.NONE.getFilename(), model);
    }

    static IdlTokenizer create(String filename, CharSequence model) {
        return new DefaultTokenizer(filename, model);
    }

    String getSourceFilename();

    CharSequence getModel();

    default CharSequence getModel(int start, int end) {
        return getModel().subSequence(start, end).toString();
    }

    int getPosition();

    int getLine();

    int getColumn();

    IdlToken getCurrentToken();

    int getCurrentTokenLine();

    int getCurrentTokenColumn();

    int getCurrentTokenStart();

    int getCurrentTokenEnd();

    default int getCurrentTokenSpan() {
        return getCurrentTokenEnd() - getCurrentTokenStart();
    }

    default SourceLocation getCurrentTokenLocation() {
        return new SourceLocation(getSourceFilename(), getCurrentTokenLine(), getCurrentTokenColumn());
    }

    default CharSequence getCurrentTokenLexeme() {
        return getModel(getCurrentTokenStart(), getCurrentTokenEnd());
    }

    CharSequence getCurrentTokenStringSlice();

    default CharSequence getCurrentTextBlockContents() {
        throw new UnsupportedOperationException();
    }

    Number getCurrentTokenNumberValue();

    String getCurrentTokenError();

    default void expect(IdlToken token) {
        if (getCurrentToken() != token) {
            throw LoaderUtils.idlSyntaxError(LoaderUtils.idlExpectMessage(this, token), getCurrentTokenLocation());
        }
    }

    default IdlToken expect(IdlToken... tokens) {
        IdlToken currentTokenType = getCurrentToken();

        for (IdlToken token : tokens) {
            if (currentTokenType == token) {
                return token;
            }
        }

        throw LoaderUtils.idlSyntaxError(LoaderUtils.idlExpectMessage(this, tokens), getCurrentTokenLocation());
    }

    default boolean isCurrentLexeme(CharSequence chars) {
        CharSequence lexeme = getCurrentTokenLexeme();
        int testLength = chars.length();
        if (lexeme.length() != testLength) {
            return false;
        }
        for (int i = 0; i < testLength; i++) {
            if (lexeme.charAt(i) != chars.charAt(i)) {
                return false;
            }
        }
        return true;
    }
}

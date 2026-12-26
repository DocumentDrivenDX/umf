/* SPDX-License-Identifier: MIT OR Apache-2.0 */
#ifndef UMF_H
#define UMF_H

#include <stddef.h>
#include <stdint.h>

/* The ABI shape version. 1 for this design. */
uint32_t umf_abi_version(void);

/* Runs one operation. `request` is `request_len` bytes of UTF-8 JSON, borrowed for
 * the call only. On return `*result` and `*result_len` hold a UTF-8 JSON envelope
 * owned by the library; release it with umf_free. Returns a UMF_STATUS_* code. */
int32_t umf_call(const uint8_t *request, size_t request_len,
                 uint8_t **result, size_t *result_len);

/* Releases a result from umf_call. Accepts NULL. */
void umf_free(uint8_t *result, size_t result_len);

#define UMF_STATUS_OK        0
#define UMF_STATUS_REFUSED   1
#define UMF_STATUS_BAD_CALL  2
#define UMF_STATUS_INTERNAL  3

#endif

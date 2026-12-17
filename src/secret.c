#include <libsecret/secret.h>
#include <string.h>

static const SecretSchema schema = {
    .name = "com.liliangshan.aiimagebridge.Master",
    .flags = SECRET_SCHEMA_NONE,
    .attributes = {{"service", SECRET_SCHEMA_ATTRIBUTE_STRING}, {NULL, 0}}
};

int bridge_secret(const char *service, char *buffer, int write_key) {
    GError *err = NULL;
    if (write_key) {
        gboolean ok = secret_password_store_sync(&schema, SECRET_COLLECTION_DEFAULT,
            "AI Image Bridge master key", buffer, NULL, &err, "service", service, NULL);
        g_clear_error(&err);
        return ok ? 1 : -1;
    }
    char *password = secret_password_lookup_sync(&schema, NULL, &err, "service", service, NULL);
    if (err) { g_clear_error(&err); return -1; }
    if (!password) return 0;
    int valid = strlen(password) == 44;
    if (valid) memcpy(buffer, password, 44);
    secret_password_free(password);
    return valid ? 1 : -1;
}

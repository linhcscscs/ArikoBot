using System.Text;
using System.Text.Json;
using Microsoft.AspNetCore.Mvc;

/// <summary>A server sentence paired with its language code (from frontend/src/lang) and optional formatting arguments.</summary>
public readonly record struct I18nText(string Text, string? Code = null, string[]? Args = null)
{
    public override string ToString() => Text;
}

/// <summary>
/// HTTP error response: body stays the plain Vietnamese sentence for old clients (and Flows.cs reading ObjectResult.Value),
/// while X-I18n-Code (+ base64 UTF-8 JSON X-I18n-Args) carries the language code for clients that prefer it.
/// </summary>
public class I18nResult : ObjectResult
{
    public I18nText I18n { get; }

    public I18nResult(int statusCode, I18nText text) : base(text.Text)
    {
        StatusCode = statusCode;
        I18n = text;
    }

    static bool SafeCode(string? code) =>
        !string.IsNullOrEmpty(code) && code.Length <= 128 && code.All(c => c is (>= 'A' and <= 'Z') or (>= '0' and <= '9') or '_');

    public override Task ExecuteResultAsync(ActionContext context)
    {
        if (SafeCode(I18n.Code))
        {
            var headers = context.HttpContext.Response.Headers;
            if (I18n.Args is { Length: > 0 })
            {
                var encoded = Convert.ToBase64String(Encoding.UTF8.GetBytes(JsonSerializer.Serialize(I18n.Args)));
                if (encoded.Length <= 4096)
                {
                    headers["X-I18n-Code"] = I18n.Code;
                    headers["X-I18n-Args"] = encoded;
                }
            }
            else
            {
                headers["X-I18n-Code"] = I18n.Code;
            }
        }
        return base.ExecuteResultAsync(context);
    }
}

public static class I18n
{
    public static I18nText Of(string code, string text, params string[] args) =>
        new(text, code, args.Length > 0 ? args : null);

    public static T With<T>(this T e, string code, params string[] args) where T : Exception
    {
        e.Data["i18n.code"] = code;
        if (args.Length > 0) e.Data["i18n.args"] = args;
        else e.Data.Remove("i18n.args");
        return e;
    }

    public static T With<T>(this T e, I18nText text) where T : Exception =>
        string.IsNullOrEmpty(text.Code) ? e : e.With(text.Code, text.Args ?? []);

    public static I18nText From(Exception e) =>
        e.Data["i18n.code"] is string code
            ? new(e.Message, code, e.Data["i18n.args"] as string[])
            : new(e.Message);

    public static I18nResult Reply(int status, string code, string text, params string[] args) =>
        new(status, Of(code, text, args));

    public static I18nResult Reply(int status, I18nText text) => new(status, text);

    public static I18nResult Bad(string code, string text, params string[] args) => Reply(400, code, text, args);
    public static I18nResult Bad(I18nText text) => Reply(400, text);
    public static I18nResult Bad(Exception e) => Reply(400, From(e));
    public static I18nResult Forbidden(string code, string text, params string[] args) => Reply(403, code, text, args);
    public static I18nResult NotFound(string code, string text, params string[] args) => Reply(404, code, text, args);
    public static I18nResult NotFound(Exception e) => Reply(404, From(e));
    public static I18nResult Conflict(string code, string text, params string[] args) => Reply(409, code, text, args);
    public static I18nResult Conflict(I18nText text) => Reply(409, text);
    public static I18nResult TooMany(string code, string text, params string[] args) => Reply(429, code, text, args);
    public static I18nResult TooMany(Exception e) => Reply(429, From(e));
}

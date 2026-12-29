using Microsoft.AspNetCore.Mvc;

[ApiController]
[Route("api/setup")]
public class SetupController(SetupService setup) : ControllerBase
{
    [HttpGet] public IActionResult Get() => Ok(new { state = setup.State, message = setup.Message, messageCode = setup.MessageInfo.Code, messageArgs = setup.MessageInfo.Args });
}

# Freefall Windows desktop companion: WPF shell, persistent native Live client.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework,PresentationCore,WindowsBase,System.Windows.Forms,System.Drawing
if(-not ('FreefallDesktopNative' -as [type])){
 Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;public static class FreefallDesktopNative{[StructLayout(LayoutKind.Sequential)]public struct POINT{public int X;public int Y;}[StructLayout(LayoutKind.Sequential)]public struct RECT{public int Left;public int Top;public int Right;public int Bottom;}[DllImport("user32.dll",SetLastError=true)]public static extern bool GetCursorPos(out POINT point);[DllImport("user32.dll",SetLastError=true)]public static extern bool GetWindowRect(IntPtr hwnd,out RECT rect);[DllImport("user32.dll",SetLastError=true)]public static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int cx,int cy,uint flags);}'
}
$script:mutex=[Threading.Mutex]::new($false,'Local\FreefallBuddyCompanion')
if(-not $script:mutex.WaitOne(0)){exit 0}
$script:ownerToken=$null;$script:proc=$null;$script:log='';$script:stdoutReadTask=$null;$script:stderrReadTask=$null;$script:micMuted=$false;$script:agentPaused=$false;$script:tray=$null;$script:agentState='IDLE';$script:orbGlow=$null;$script:stateRing=$null;$script:bubbleText=$null
function Resolve-Runtime {
 $root=(Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
 $embedded=Join-Path $PSScriptRoot 'brain\python\python.exe';$venv=Join-Path $root '.venv\Scripts\python.exe'
 if(Test-Path $embedded){$script:python=$embedded;$script:prefix=@('-I','-B','-m','freefall.cli');$script:cwd=$PSScriptRoot;$envFile=Join-Path $PSScriptRoot '.env';if(-not(Test-Path $envFile)){$envFile=Join-Path $env:APPDATA 'Freefall\.env'};$script:clientExe=Join-Path $PSScriptRoot 'bin\freefall-windows.exe'}
 elseif(Test-Path $venv){$script:python=$venv;$script:prefix=@('-B','-m','freefall.cli');$script:cwd=$root;$envFile=Join-Path $root '.env';$script:clientExe=Join-Path $root 'clients\target\release\freefall-windows.exe'}
 else{throw 'Freefall Python runtime was not found.'}
 if(-not(Test-Path $script:clientExe)){throw 'The native Freefall Windows client is missing. Rebuild or reinstall Freefall.'}
 if(Test-Path $envFile){$env:FREEFALL_ENV_FILE=$envFile}
 if(-not $env:FREEFALL_PROVIDER){$env:FREEFALL_PROVIDER='gemini:gemini-3.1-flash-lite'}
 if(-not $env:FREEFALL_DECIDER){$env:FREEFALL_DECIDER='gemini:gemini-decision-2'}
 if(-not $env:FREEFALL_LIVE_PROVIDER){$env:FREEFALL_LIVE_PROVIDER='gemini-live:gemini-4-live'}
  if(-not $env:FREEFALL_STT){$env:FREEFALL_STT='gemini:gemini-3.1-flash-lite'}
  if(-not $env:FREEFALL_STT_EARLY){$env:FREEFALL_STT_EARLY='off'}
 $script:brainUrl='ws://127.0.0.1:8765/v1/session'
}
function Test-BrainReady{$tcp=[Net.Sockets.TcpClient]::new();try{$p=$tcp.BeginConnect('127.0.0.1',8765,$null,$null);if(-not $p.AsyncWaitHandle.WaitOne(300)){return $false};$tcp.EndConnect($p);return $true}catch{return $false}finally{$tcp.Dispose()}}
function Get-BrainProcess {
 $expected=(Join-Path $PSScriptRoot 'brain\python\python.exe')
 Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Where-Object {
  $_.Name -eq 'python.exe' -and $_.CommandLine -like '*freefall.cli serve*' -and $_.ExecutablePath -eq $expected
 }
}
function Stop-Brain {
 $stale=Get-BrainProcess
 foreach($p in $stale){Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue}
 for($i=0;$i -lt 30;$i++){if(-not(Test-BrainReady)){break};Start-Sleep -Milliseconds 100}
 $script:brainPid=$null
 $script:ownerToken=$null
}
function Ensure-Brain {
 if(Test-BrainReady){
  if($script:ownerToken){$p=Get-BrainProcess|Select-Object -First 1;if($p){$script:brainPid=$p.ProcessId};return}
  # A previous companion may have exited while leaving its brain alive with
  # an obsolete owner token. Recycle only our own installed Freefall brain.
  $stale=Get-BrainProcess
  if($stale){Stop-Brain}
  if(Test-BrainReady){throw 'A Freefall brain is running but is not owned by this companion. Stop that brain and restart Freefall.'}
 }
 $launcher=Join-Path $PSScriptRoot 'freefall-brain.cmd'
 if(-not(Test-Path $launcher)){throw 'Freefall brain launcher is missing.'}
 $bytes=New-Object byte[] 32
 $rng=[Security.Cryptography.RandomNumberGenerator]::Create()
 try{$rng.GetBytes($bytes)}finally{$rng.Dispose()}
 $script:ownerToken=[Convert]::ToBase64String($bytes)
 [Array]::Clear($bytes,0,$bytes.Length)
 $env:FREEFALL_OWNER_TOKEN=$script:ownerToken
 try{Start-Process -FilePath $env:ComSpec -ArgumentList @('/c',('"' + $launcher + '"')) -WindowStyle Hidden|Out-Null}
 finally{Remove-Item Env:FREEFALL_OWNER_TOKEN -ErrorAction SilentlyContinue}
 for($i=0;$i -lt 80;$i++){
  if(Test-BrainReady){$p=Get-BrainProcess|Select-Object -First 1;if($p){$script:brainPid=$p.ProcessId};return}
  Start-Sleep -Milliseconds 250
 }
 $script:ownerToken=$null
 throw 'Local Freefall brain did not become ready on 127.0.0.1:8765.'
}
function Quote-Arg([string]$v){if($v.Length -eq 0){return '""'};if($v -notmatch '[\s"]'){return $v};$q=[regex]::Replace($v,'(\\*)"','$1$1\"');$q=[regex]::Replace($q,'(\\+)$','$1$1');return '"'+$q+'"'}
function Write-Activity([string]$line){if([string]::IsNullOrWhiteSpace($line)){return};$script:log+=$line+[Environment]::NewLine;if($script:log.Length -gt 14000){$script:log=$script:log.Substring($script:log.Length-14000)};$output.Text=$script:log;$output.ScrollToEnd()}
function Send-Control([string]$command){if($script:proc -and -not $script:proc.HasExited){try{$script:proc.StandardInput.WriteLine($command);return $true}catch{Write-Activity ('Control error: '+$_.Exception.Message)}};return $false}
function Set-CompanionState([string]$state,[string]$detail=''){
 $key=$state.Trim().ToUpperInvariant();$colors=@{IDLE='#FF79DCC5';LISTENING='#FF52D6B0';THINKING='#FFFFC36B';PLANNING='#FFB49BFF';ACTING='#FF70C8FF';WORKING='#FF70C8FF';OBSERVING='#FF82D9E8';SPEAKING='#FF8DE4C5';WAITING='#FFFFC36B';PAUSED='#FF9BAAB4';ERROR='#FFFF6666';COMPLETED='#FF79DCC5';DONE='#FF79DCC5'}
 if(-not $colors.ContainsKey($key)){$key='IDLE'}
 $script:agentState=$key;$status.Text=if($detail){$detail.ToUpperInvariant()}else{$key}
 if($script:stateRing){$script:stateRing.Stroke=[Windows.Media.BrushConverter]::new().ConvertFromString($colors[$key])}
 if($script:orbGlow){$script:orbGlow.Fill=[Windows.Media.BrushConverter]::new().ConvertFromString($colors[$key])}
 if($script:orbCore){$script:orbCore.Stroke=[Windows.Media.BrushConverter]::new().ConvertFromString($colors[$key])}
}
function Set-Bubble([string]$text){if([string]::IsNullOrWhiteSpace($text)){return};$clean=$text.Trim();if($clean.Length -gt 180){$clean=$clean.Substring(0,177)+'...'};if($script:bubbleText){$script:bubbleText.Text=$clean}}
function Handle-OutputLine([string]$line){
 if($line.StartsWith('LIVE_READY')){$talk.Content='Voice input active';$mic.IsEnabled=$true;$pause.IsEnabled=$true;$stopTask.IsEnabled=$true;$stopAll.IsEnabled=$true;Set-CompanionState 'LISTENING' 'LISTENING - TEXT MODE'}
 elseif($line -eq 'MIC_MUTED'){$mic.Content='Unmute mic';$script:micMuted=$true;Set-CompanionState 'PAUSED' 'MICROPHONE MUTED'}
 elseif($line -eq 'MIC_UNMUTED'){$mic.Content='Mute mic';$script:micMuted=$false;Set-CompanionState 'LISTENING' 'LISTENING - TEXT MODE'}
 elseif($line -eq 'AGENT_PAUSED'){$pause.Content='Resume';$script:agentPaused=$true;Set-CompanionState 'PAUSED'}
 elseif($line -eq 'AGENT_RESUMED'){$pause.Content='Pause';$script:agentPaused=$false;Set-CompanionState 'LISTENING'}
 elseif($line -eq 'TASK_STOP_REQUESTED'){Set-CompanionState 'PAUSED' 'STOPPING CURRENT TASK'}
 elseif($line -eq 'SPEECH_INTERRUPTED'){Set-CompanionState 'LISTENING' 'INTERRUPTED - LISTENING'}
 elseif($line -eq 'LIVE_STOPPED'){Set-CompanionState 'IDLE' 'READY - STOPPED'}
 elseif($line.StartsWith('STATE: ')){
  $label=$line.Substring(7).Trim();$map=@{Listening='LISTENING';Thinking='THINKING';Working='ACTING';'Waiting for you'='WAITING';Paused='PAUSED'}
  if($map.ContainsKey($label)){Set-CompanionState $map[$label] $label}
 }
 elseif($line.StartsWith('USER: ')){Set-Bubble ('You: '+$line.Substring(6));Set-CompanionState 'THINKING'}
 elseif($line.StartsWith('ASSISTANT: ')){Set-Bubble ('Freefall: '+$line.Substring(11));Set-CompanionState 'WORKING' 'TEXT RESPONSE'}
 elseif($line.StartsWith('SAY: ')){Set-Bubble ('Freefall: '+$line.Substring(5));Set-CompanionState 'WAITING' 'WAITING FOR YOU'}
  elseif($line -eq 'VOICE_CAPTURE_STARTED'){Set-CompanionState 'LISTENING' 'HEARING YOUR REQUEST'}
  elseif($line -eq 'VOICE_UTTERANCE_SUBMITTED'){Set-CompanionState 'THINKING' 'TRANSCRIBING AND DECIDING'}
 elseif($line.StartsWith('AUDIO_ERROR ') -or $line.StartsWith('CONTROL_ERROR ') -or $line.StartsWith('EMERGENCY_STOP')){Set-Bubble $line;Set-CompanionState 'ERROR'}
 elseif($line.StartsWith('LIVE_STATE on=false')){Set-CompanionState 'ERROR' 'VOICE INPUT ERROR';Set-Bubble $line}
 Write-Activity $line
}
function Move-BuddyNearPointer {
 if($panel.Visibility -eq 'Visible' -or -not $window.IsVisible){return}
 $point=[FreefallDesktopNative+POINT]::new()
 if(-not [FreefallDesktopNative]::GetCursorPos([ref]$point)){return}
 $handle=[System.Windows.Interop.WindowInteropHelper]::new($window).Handle
 if($handle -eq [IntPtr]::Zero){return}
 $rect=[FreefallDesktopNative+RECT]::new()
 if(-not [FreefallDesktopNative]::GetWindowRect($handle,[ref]$rect)){return}
 $width=[Math]::Max(1,$rect.Right-$rect.Left);$height=[Math]::Max(1,$rect.Bottom-$rect.Top)
 $screen=[Windows.Forms.Screen]::FromPoint([Drawing.Point]::new($point.X,$point.Y))
 $area=$screen.WorkingArea
 $leftOfPointer=$point.X -gt ($area.Left+$area.Width/2)
 $abovePointer=$point.Y -gt ($area.Top+$area.Height/2)
 $targetX=if($leftOfPointer){$point.X-$width-26}else{$point.X+26}
 $targetY=if($abovePointer){$point.Y-$height-26}else{$point.Y+26}
 $targetX=[Math]::Max($area.Left,[Math]::Min($area.Right-$width,$targetX))
 $targetY=[Math]::Max($area.Top,[Math]::Min($area.Bottom-$height,$targetY))
 $x=[int][Math]::Round($rect.Left+($targetX-$rect.Left)*0.18)
 $y=[int][Math]::Round($rect.Top+($targetY-$rect.Top)*0.18)
 # Keep the buddy topmost without activating it; the pointer stays outside
 # its small hit target so ordinary desktop clicks go to the user's app.
 [FreefallDesktopNative]::SetWindowPos($handle,[IntPtr](-1),$x,$y,0,0,0x0011)|Out-Null
}

function Show-Panel([bool]$show){
 if($show){
  $window.Width=520;$window.Height=470;$orbView.Visibility='Collapsed';$panel.Visibility='Visible'
  $window.Show();$window.Activate();$window.UpdateLayout()
  # Place the panel on the monitor that currently owns the pointer, using
  # physical window bounds so mixed-DPI monitor layouts remain in bounds.
  $cursor=[Windows.Forms.Cursor]::Position
  $area=[Windows.Forms.Screen]::FromPoint($cursor).WorkingArea
  $handle=[System.Windows.Interop.WindowInteropHelper]::new($window).Handle
  $rect=[FreefallDesktopNative+RECT]::new()
  if($handle -ne [IntPtr]::Zero -and [FreefallDesktopNative]::GetWindowRect($handle,[ref]$rect)){
   $width=$rect.Right-$rect.Left;$height=$rect.Bottom-$rect.Top
$x=[Math]::Max($area.Left,[int]($area.Left+($area.Width-$width)/2))
$y=[Math]::Max($area.Top+12,[int]($area.Top+28))
   [FreefallDesktopNative]::SetWindowPos($handle,[IntPtr](-1),$x,$y,0,0,0x0001)|Out-Null
  }
 }else{
  $window.Width=78;$window.Height=78;$orbView.Visibility='Visible';$panel.Visibility='Collapsed'
 }
}

function Start-Task([string]$task,[bool]$liveMode){if($script:proc -and -not $script:proc.HasExited){if($liveMode -and $task){Send-Control ('text:'+$task);Show-Panel $true;return};if($liveMode){Show-Panel $true;return};[System.Windows.MessageBox]::Show($window,'A session is already running. Stop all before starting another.','Freefall')|Out-Null;return};if($liveMode){$consent=[System.Windows.MessageBox]::Show($window,"VOICE INPUT + TEXT-ONLY DESKTOP CONTROL`n`nFreefall will continuously listen through your microphone, transcribe your speech to text, and show recognized words and task progress in this floating panel. Gemini Live voice conversation and speaker playback are disabled. Speech transcription and screen context use your configured Gemini models. Freefall may move your mouse and type in drive mode. Use Mute mic to stop audio; press Esc twice for emergency stop. Sensitive actions remain guarded.`n`nAllow this session?",'Allow Freefall live access?',[System.Windows.MessageBoxButton]::YesNo,[System.Windows.MessageBoxImage]::Warning);if($consent -ne [System.Windows.MessageBoxResult]::Yes){$status.Text='LIVE CANCELLED';Write-Activity 'Live session cancelled.';return}};try{Resolve-Runtime}catch{Write-Activity $_.Exception.Message;$status.Text='RUNTIME NOT READY';return};if($liveMode){try{Ensure-Brain}catch{Write-Activity $_.Exception.Message;$status.Text='BRAIN NOT READY';return};$exe=$script:clientExe;$args=@('--live-session','--voice-text','--silent','--brain',$script:brainUrl,'--mode','drive','--drive-consent');if($task){$args+=@('--text',$task)}}else{$exe=$script:python;$args=@($script:prefix)+@('run','--text',$task,'--quiet')};$psi=[Diagnostics.ProcessStartInfo]::new();$psi.FileName=$exe;$psi.Arguments=(($args|ForEach-Object{Quote-Arg ([string]$_)}) -join ' ');$psi.WorkingDirectory=$script:cwd;$psi.UseShellExecute=$false;$psi.CreateNoWindow=$true;$psi.RedirectStandardOutput=$true;$psi.RedirectStandardError=$true;$psi.RedirectStandardInput=$true;if($liveMode -and $script:ownerToken){$psi.EnvironmentVariables["FREEFALL_OWNER_TOKEN"]=$script:ownerToken};$psi.StandardOutputEncoding=[Text.Encoding]::UTF8;$psi.StandardErrorEncoding=[Text.Encoding]::UTF8;$p=[Diagnostics.Process]::new();$p.StartInfo=$psi;if(-not $p.Start()){Write-Activity 'Could not start Freefall.';return};$script:stdoutReadTask=$p.StandardOutput.ReadLineAsync();$script:stderrReadTask=$p.StandardError.ReadLineAsync();$script:proc=$p;$script:log='';$output.Clear();$script:micMuted=$false;$script:agentPaused=$false;$mic.Content='Mute mic';$pause.Content='Pause';$mic.IsEnabled=$liveMode;$pause.IsEnabled=$liveMode;$stopTask.IsEnabled=$liveMode;$stopAll.IsEnabled=$liveMode;if($liveMode){Set-CompanionState 'LISTENING' 'STARTING - TEXT VOICE'}else{Set-CompanionState 'PLANNING' 'RUNNING - PREVIEW'};Write-Activity 'Starting Freefall...';Show-Panel $false}

$xamlText=@"
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml" Width="78" Height="78" WindowStyle="None" ResizeMode="NoResize" AllowsTransparency="True" Background="#01000000" Topmost="True" ShowInTaskbar="False"><Grid Background="#01000000"><Grid x:Name="OrbView"><Button x:Name="Orb" Width="66" Height="66" Background="#FF17232E" BorderBrush="#FF79DCC5" BorderThickness="1.5" Cursor="Hand"><Button.Template><ControlTemplate TargetType="Button"><Grid><Ellipse Width="8" Height="8" Margin="0,0,43,3" HorizontalAlignment="Center" VerticalAlignment="Center" Fill="#6679DCC5" Opacity=".35"/><Ellipse Width="5" Height="5" Margin="0,0,53,15" HorizontalAlignment="Center" VerticalAlignment="Center" Fill="#8879DCC5" Opacity=".28"/><Ellipse Width="3" Height="3" Margin="0,0,58,27" HorizontalAlignment="Center" VerticalAlignment="Center" Fill="#AA79DCC5" Opacity=".2"/><Ellipse x:Name="Glow" Fill="#5588D8C5"/><Ellipse x:Name="StateRing" Margin="1" Stroke="#FF79DCC5" StrokeThickness="2" Opacity=".55"/><Ellipse x:Name="Core" Margin="6" Fill="#FF17232E" Stroke="#FF79DCC5" StrokeThickness="1.2"/><Path Data="M 32,13 C 24,25 19,29 19,37 A 13,13 0 1 0 45,37 C 45,29 40,25 32,13 Z" Fill="#FF79E2C5" Stroke="#FFE4FFF6" StrokeThickness="1"/></Grid></ControlTemplate></Button.Template></Button></Grid><Border x:Name="Panel" Visibility="Collapsed" CornerRadius="22" Background="#F0182630" BorderBrush="#6679DCC5" BorderThickness="1" Padding="17"><Grid><Grid.RowDefinitions><RowDefinition Height="Auto"/><RowDefinition Height="Auto"/><RowDefinition Height="Auto"/><RowDefinition Height="*"/><RowDefinition Height="Auto"/></Grid.RowDefinitions><Grid Grid.Row="0" Margin="0,0,0,12"><Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions><StackPanel><TextBlock Text="FREEFALL" Foreground="#FFF5FAF8" FontSize="15" FontWeight="Bold"/><TextBlock x:Name="Status" Text="READY - PREVIEW MODE" Foreground="#FF8FE0C9" FontSize="10" Margin="0,3,0,0"/><TextBlock x:Name="BubbleText" Text="Ready when you are" Foreground="#FFD4E9E2" FontSize="10" Margin="0,5,8,0" TextTrimming="CharacterEllipsis" MaxWidth="320"/></StackPanel><Button x:Name="Close" Grid.Column="1" Content="x" Width="30" Height="30" FontSize="20" Background="#223C5260" Foreground="White" BorderThickness="0"/></Grid><TextBlock Grid.Row="1" Text="Tell Freefall what to do" Foreground="#FFE5EFEC" FontSize="13" Margin="0,0,0,8"/><TextBox x:Name="Request" Grid.Row="2" MinHeight="54" MaxHeight="68" AcceptsReturn="True" TextWrapping="Wrap" VerticalScrollBarVisibility="Auto" Padding="10" FontSize="13" Foreground="#FFF5FAF8" Background="#FF263744" BorderBrush="#5579DCC5" CaretBrush="White" Text="Describe a task."/><Grid Grid.Row="3" Margin="0,12,0,10"><Grid.RowDefinitions><RowDefinition Height="Auto"/><RowDefinition Height="*"/></Grid.RowDefinitions><TextBlock Text="LIVE ACTIVITY · TEXT ONLY" Foreground="#FF8FA9A7" FontSize="10" FontWeight="SemiBold" Margin="0,0,0,6"/><TextBox x:Name="Output" Grid.Row="1" IsReadOnly="True" TextWrapping="Wrap" AcceptsReturn="True" VerticalScrollBarVisibility="Auto" Padding="10" FontSize="11" Foreground="#FFD9E6E2" Background="#AA101A22" BorderBrush="#334E6B73"/></Grid><StackPanel Grid.Row="4"><Grid Margin="0,0,0,8"><Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="8"/><ColumnDefinition Width="*"/></Grid.ColumnDefinitions><Button x:Name="Preview" Grid.Column="0" Content="Preview" Height="38" Background="#FF334957" Foreground="White" BorderThickness="0" FontWeight="SemiBold"/><Button x:Name="Run" Grid.Column="2" Content="Allow &amp; Run" Height="38" Background="#FF147D69" Foreground="White" BorderThickness="0" FontWeight="SemiBold"/></Grid><Button x:Name="Talk" Content="Start voice input" Height="34" Background="#223C756A" Foreground="#FFB9E8DA" BorderBrush="#5579DCC5" BorderThickness="1"/><Grid Margin="0,8,0,0"><Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="5"/><ColumnDefinition Width="*"/><ColumnDefinition Width="5"/><ColumnDefinition Width="*"/><ColumnDefinition Width="5"/><ColumnDefinition Width="*"/></Grid.ColumnDefinitions><Button x:Name="Mic" Grid.Column="0" Content="Mute mic" Height="32" IsEnabled="False" Background="#FF334957" Foreground="White" BorderThickness="0" FontSize="10"/><Button x:Name="Pause" Grid.Column="2" Content="Pause" Height="32" IsEnabled="False" Background="#FF334957" Foreground="White" BorderThickness="0" FontSize="10"/><Button x:Name="StopTask" Grid.Column="4" Content="Stop task" Height="32" IsEnabled="False" Background="#FF75502E" Foreground="White" BorderThickness="0" FontSize="10"/><Button x:Name="StopAll" Grid.Column="6" Content="Stop all" Height="32" IsEnabled="False" Background="#FF8A3434" Foreground="White" BorderThickness="0" FontSize="10"/></Grid><TextBlock Text="Speak naturally or type above. Freefall shows your transcript, actions, and questions here. No spoken replies. Mute mic, pause, or stop at any time. Press Esc twice for emergency stop." Foreground="#FF91A6A5" FontSize="10" TextWrapping="Wrap" Margin="0,9,0,0"/></StackPanel></Grid></Border></Grid></Window>
"@
[xml]$xaml=$xamlText
$window=[Windows.Markup.XamlReader]::Load([Xml.XmlNodeReader]::new($xaml))
$orbView=$window.FindName('OrbView');$panel=$window.FindName('Panel');$orb=$window.FindName('Orb');$close=$window.FindName('Close');$request=$window.FindName('Request');$output=$window.FindName('Output');$status=$window.FindName('Status');$preview=$window.FindName('Preview');$run=$window.FindName('Run');$talk=$window.FindName('Talk');$mic=$window.FindName('Mic');$pause=$window.FindName('Pause');$stopTask=$window.FindName('StopTask');$stopAll=$window.FindName('StopAll');$script:bubbleText=$window.FindName('BubbleText');$script:orbGlow=$orb.Template.FindName('Glow',$orb);$script:stateRing=$orb.Template.FindName('StateRing',$orb);$script:orbCore=$orb.Template.FindName('Core',$orb)
$timer=[Windows.Threading.DispatcherTimer]::new();$timer.Interval=[TimeSpan]::FromMilliseconds(40)
$timer.Add_Tick({Move-BuddyNearPointer;$phase=[DateTime]::UtcNow.TimeOfDay.TotalSeconds;$pulse=0.48+0.22*[Math]::Sin($phase*2.2);if($script:orbGlow){$script:orbGlow.Opacity=if($script:agentState -eq 'IDLE'){$pulse*.75}else{$pulse}};if($script:stateRing){$script:stateRing.Opacity=.28+.28*[Math]::Sin($phase*2.2)};$p=$script:proc;if(-not $p){return};try{if($script:stdoutReadTask -and $script:stdoutReadTask.IsCompleted){$line=$script:stdoutReadTask.GetAwaiter().GetResult();if($null -ne $line){Handle-OutputLine $line;$script:stdoutReadTask=$p.StandardOutput.ReadLineAsync()}else{$script:stdoutReadTask=$null}};if($script:stderrReadTask -and $script:stderrReadTask.IsCompleted){$line=$script:stderrReadTask.GetAwaiter().GetResult();if($null -ne $line){Write-Activity ('ERROR: '+$line);$script:stderrReadTask=$p.StandardError.ReadLineAsync()}else{$script:stderrReadTask=$null}};if($p.HasExited){$p.WaitForExit();$code=$p.ExitCode;$script:ownerToken=$null;$script:proc=$null;$script:stdoutReadTask=$null;$script:stderrReadTask=$null;$mic.IsEnabled=$false;$pause.IsEnabled=$false;$stopTask.IsEnabled=$false;$stopAll.IsEnabled=$false;$talk.Content='Start voice input';if($code -eq 0){$status.Text='READY - TASK FINISHED';Write-Activity 'Task finished.'}else{$status.Text="TASK ENDED - EXIT $code";Write-Activity "Task exited with code $code."}}}catch{Write-Activity ('Task monitor error: '+$_.Exception.Message);$status.Text='MONITOR ERROR'}})
$orb.Add_Click({Show-Panel $true});$close.Add_Click({Show-Panel $false});$preview.Add_Click({$t=$request.Text.Trim();if($t -and $t -ne 'Describe a task.'){Start-Task $t $false}});$run.Add_Click({$t=$request.Text.Trim();if($t -and $t -ne 'Describe a task.'){if($script:proc -and -not $script:proc.HasExited){Send-Control ('text:'+$t)}else{Start-Task $t $true}}});$talk.Add_Click({if($script:proc -and -not $script:proc.HasExited){Show-Panel $true}else{Start-Task '' $true}})
$mic.Add_Click({if($script:micMuted){if(Send-Control 'unmute'){$mic.Content='Mute mic'}}else{if(Send-Control 'mute'){$mic.Content='Unmute mic'}}});$pause.Add_Click({if($script:agentPaused){if(Send-Control 'resume'){$pause.Content='Pause'}}else{if(Send-Control 'pause'){$pause.Content='Resume'}}});$stopTask.Add_Click({Send-Control 'stop-task'|Out-Null});$stopAll.Add_Click({Send-Control 'stop-all'|Out-Null;$status.Text='STOPPING - LIVE SESSION';$deadline=(Get-Date).AddSeconds(3);while($script:proc -and -not $script:proc.HasExited -and (Get-Date) -lt $deadline){Start-Sleep -Milliseconds 100};Stop-Brain;Write-Activity 'Freefall brain stopped; next session will get a fresh credential.'});$request.Add_GotFocus({if($request.Text -eq 'Describe a task.'){$request.Clear()}})
$script:tray=[System.Windows.Forms.NotifyIcon]::new();$script:tray.Icon=[System.Drawing.SystemIcons]::Application;$script:tray.Text='Freefall assistant';$menu=[System.Windows.Forms.ContextMenuStrip]::new();$openItem=$menu.Items.Add('Open Freefall');$exitItem=$menu.Items.Add('Exit companion');$openItem.Add_Click({Show-Panel $true});$exitItem.Add_Click({if($script:proc -and -not $script:proc.HasExited){Send-Control 'stop-all';Write-Activity 'Stopping live session before exit.'}else{Stop-Brain;$window.Close()}});$script:tray.ContextMenuStrip=$menu;$script:tray.Add_DoubleClick({Show-Panel $true});$script:tray.Visible=$true
$window.Add_Closing({if($script:proc -and -not $script:proc.HasExited){Send-Control 'stop-all';$_.Cancel=$true;Show-Panel $false;return};$timer.Stop();if($script:tray){$script:tray.Visible=$false;$script:tray.Dispose()};if($script:mutex){$script:mutex.ReleaseMutex();$script:mutex.Dispose()}})
$window.Add_SourceInitialized({Show-Panel $false});$timer.Start();$window.Show();[System.Windows.Threading.Dispatcher]::Run()
